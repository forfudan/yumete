//! `yumete-config` — global and per-project configuration for yumete.
//!
//! Configuration is TOML, following the XDG convention:
//!
//! - **Global** (Feature #21): `$XDG_CONFIG_HOME/yumete/config.toml`
//!   (or `~/.config/yumete/config.toml`).
//! - **Per-project local override** (Feature #22): the nearest `.yumete/config.toml`
//!   (or `.yumete.toml`) found by walking up from the working directory. Its
//!   values override the global ones, key by key.
//! - **Keymap** (Feature #23): a `[keys.normal]` table remaps Normal-mode keys.
//!
//! The loader never fails: missing files and parse errors fall back to defaults,
//! so a broken config can't stop the editor from starting.

// Warning: **兩支模組聲明擺在這裏，別擺在 `rung` 那一段之前。** `rung` 頂上那一大段
// `///` 是**它的**文檔（紙與墨的階梯），中間插一行 `pub mod` 就把那段註釋搶過去，
// 而編譯照過、測試照綠——文檔掛在誰身上是看不見的。
pub mod faults;
pub mod helix;
pub mod panel;
pub mod settings_ui;
pub mod write_back;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

pub use yumete_cjk::{
    Flavor, FlavorItem, FlavorLevel, KeyPreset, Layout, Margin, DEFAULT_ZONG_GAP,
    DEFAULT_ZONG_LENGTH, TATECHUYOKO_CLASSIC, TATECHUYOKO_MAX,
};

/// **LazyVim's keys laid out in yumete's config, one copy**.
/// `yumete --import lazyvim` writes it, and the docs site's
/// `from/lazyvim.md` shows it: a test in the `yumete` crate holds the
/// page's TOML blocks to this file, so the two cannot drift apart.
pub const LAZYVIM: &str = include_str!("lazyvim.toml");

/// How line numbers are displayed in the gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineNumbers {
    /// The absolute 1-based line number on every line.
    Absolute,
    /// The distance from the cursor line, with the cursor line absolute.
    Relative,
    /// No line-number gutter.
    None,
}

/// How wide an East-Asian **Ambiguous** character is drawn.
///
/// Annex #11 leaves it to the environment, and the environment is the terminal
/// and its font: `—` `…` `“”` `·` `※` `▓` are one cell in a Latin font and two
/// in a CJK one. Nobody can work this out from the text — but the terminal can
/// be *asked*, which is what `Auto` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ambiguity {
    /// Ask the terminal at start-up, by printing one and reading back where the
    /// cursor landed. The default: it is the only answer that is about the
    /// terminal actually in front of the writer.
    #[default]
    Auto,
    /// Two cells, as a CJK font draws them.
    Wide,
    /// One cell, as a Latin font draws them.
    Narrow,
}

impl Ambiguity {
    /// Every word [`Ambiguity::parse`] answers to, each value's own name
    /// first: what a complaint about a misspelt one lists.
    pub const NAMES: &'static [&'static str] = &[
        "auto", "ask", "terminal", "wide", "double", "full", "narrow", "single", "half",
    ];

    /// `[editor] ambiguous_width` as written: `wide`, `double` or `full`;
    /// `narrow`, `single` or `half`; `auto`, `ask` or `terminal`. Case and
    /// blanks around the word do not matter. `None` for anything else.
    pub fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "wide" | "double" | "full" => Some(Self::Wide),
            "narrow" | "single" | "half" => Some(Self::Narrow),
            "auto" | "ask" | "terminal" => Some(Self::Auto),
            _ => None,
        }
    }
}

/// Editor behaviour settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorConfig {
    /// Tab stop width in cells — a TAB advances to the next multiple of this.
    ///
    /// **Eight**, which is the terminal's own answer and every other tool's.
    /// Four is the indent a person types; eight is where a tab has landed
    /// since teletypes, and a file written elsewhere is written to it. On a
    /// 碼表 the difference is the whole point: codes of three and four letters
    /// land in two different columns at four, and in one column at eight
    /// (#374).
    pub tab_width: usize,
    /// How far `>` and `<` shift a line, in cells.
    ///
    /// **Not the tab stop**, but a setting of its own (#374). A tab
    /// lands where a tab has landed since teletypes and a file written
    /// elsewhere is written to it; how far *this* editor shifts a line when
    /// asked is a preference, and four is the one nearly everybody has.
    pub indent_width: usize,
    /// What Tab types in Insert mode: `indent_width` spaces (`true`, the
    /// factory answer, as in VS Code and Zed) or a literal TAB. Shift-Tab
    /// types the other one. `[editor] tab_inserts = "spaces" | "tab"`.
    pub tab_spaces: bool,
    /// Line-number display mode.
    pub line_numbers: LineNumbers,
    /// Minimum number of lines to keep above/below the cursor when scrolling.
    pub scrolloff: usize,
    /// How far one notch of the mouse wheel moves, in whichever unit the page
    /// is set in — 縱 vertically, rows horizontally (Feature #222).
    ///
    /// Three by default, which is what a terminal scrolls by. A trackpad sends
    /// a burst of notches for one gesture, so on a trackpad this is a
    /// multiplier on something already large: `1` is the setting for anyone
    /// who finds the page jumps.
    pub wheel_step: usize,
    /// **Whether yumete takes the mouse** (helix's `mouse`). On by default:
    /// clicks place the cursor, a drag selects, the wheel turns the page.
    /// Off, the terminal keeps the mouse, so its own click-and-drag
    /// selection works without a modifier, and yumete sees no mouse at all.
    pub mouse: bool,
    /// **Whether a picker's list has the keys.** Off, a picker is typed
    /// into and every letter narrows its list. On, the letters walk the
    /// list and act on the entry under the highlight (`[keys.picker_list]`),
    /// `/` opens the filter line, and `Esc` or `q` closes the picker.
    pub picker_browse: bool,
    /// **Whether the pointer resting on the interface brings up what its
    /// cell cannot fit**: the status line's file name and language-server
    /// cell, a cut message, a sidebar row cut with `…`, the gutter's problem
    /// sign and the scrollbar's marks. The text itself answers only with
    /// `mouse_hover_text`. On by default; nothing with `mouse` off, which
    /// leaves the pointer to the terminal.
    pub mouse_hover: bool,
    /// **Whether the pointer resting on a word of the text shows what
    /// `Space k` would show there**: a language server's documentation in
    /// code, the 百科 entry in writing. Off by default, since a panel over
    /// the words being read is in their way; nothing without `mouse` and
    /// `mouse_hover`, and after the same `mouse_hover_delay`.
    pub mouse_hover_text: bool,
    /// How long the pointer rests on one place before that panel comes up,
    /// in milliseconds.
    pub mouse_hover_delay: usize,
    /// Whether the line-number band carries a ground of its own.
    ///
    /// Off, and the same in both layouts: 縱書 painted its number band and
    /// 橫排 did not, which is one editor with two answers to one question.
    pub line_number_fill: bool,
    /// 行號旁邊那一格說不說版本庫裏的改動（`:view-diff`，#55/#298）。
    ///
    /// **出廠開着**，跟這個編輯器裏別的「出廠關着」不一樣。那些關着的——注音、
    /// markup、拆分——畫的是**正文上面**的東西，出廠開着就等於替讀者決定了稿子
    /// 該怎麼看。這一格是**傢俱**，而且那一格本來就是空的（`GUTTER_AIR` 早就把
    /// 它留出來了），所以開着不佔版心、不挪一個字；没進版本庫、没動過、機器上
    /// 没有那個程序——三種情形都是一筆都不畫。一個要自己去找纔知道存在的東西，
    /// 等於没有。
    ///
    /// 代價是開檔與存檔各多一個子進程；量過，見 `local/development.md`。
    pub diff_gutter: bool,
    /// Whether the side-by-side diff folds each long unchanged run to one
    /// row (`:diff-fold`). Off at first: the whole text is what a writer
    /// comparing two drafts expects to see.
    pub diff_fold: bool,
    /// End-of-line diagnostics: which of a language server's messages are
    /// drawn after their line — `"off"` (the default, as helix and Zed ship
    /// it: a grammar checker tags nearly every line of prose), `"basic"`
    /// (errors and warnings) or `"full"` (every level). In prose it follows
    /// the paragraph's last row. helix's words are read as well and kept as
    /// the three ([`eol_diagnostics_word`]).
    pub end_of_line_diagnostics: String,
    /// Whether a file's vim modelines (`vim: set ts=2 ft=python:` in its
    /// first or last five lines) are read: its file type, tab stop, indent
    /// width, Tab, text width, and nothing else.
    pub modeline: bool,
    /// Whether the `.editorconfig` files in a file's folder and the folders
    /// above it are read: its indent style and size, tab width, line length
    /// (for `:hard-wrap` and `gq` only) and final newline, and a new file's
    /// line ending and charset. Under a modeline, over the file's own
    /// indentation and the settings. On, as in helix and Neovim.
    pub editorconfig: bool,
    /// **The formula under the cursor, drawn**: a float showing
    /// the `$…$` the cursor is in as typeset maths, in a terminal that can
    /// show a picture in its text (Ghostty, kitty), through the `typst`
    /// command. On; elsewhere it draws nothing either way.
    pub maths_preview: bool,
    /// **A display formula drawn in place**: under `:render full`, a
    /// display-maths block whose delimiters stand on lines of their own is
    /// shown as its typeset picture, in the rows its source takes, while
    /// the cursor is not in it. On; a terminal that cannot show a picture
    /// shows the source either way. The editing region only: the preview
    /// and the exports never read it.
    pub maths_in_place: bool,
    /// **How big the page window draws the page**: `"width"`
    /// (the default), the page as wide as the window and scrolled to the
    /// cursor, or `"page"`, the whole page in the window.
    /// `:preview-fit` sets it for the session.
    pub preview_fit: String,
    /// **The preview's page in the theme's colours**: the
    /// paper as the background, black as the text colour. Off: the page as
    /// printed. `:preview-theme` sets it for the session.
    pub preview_theme: bool,
    /// **The Markdown preview set vertically when the text is**:
    /// while the text window's page is vertical (`:vertical`), the preview
    /// runs in columns from the right as the vertical export does. On.
    /// `:preview-vertical` sets it for the session.
    pub preview_vertical: bool,
    /// **The fonts the Markdown preview is set in**, a CSS font list
    /// written as `[export] font_family` is. Empty, the default: the
    /// export's fonts, so a preview and its export look alike until the
    /// writer wants them apart (a screen face to read in, a book face to
    /// print in). `:export-as-preview` takes it too; `:export` never does.
    pub preview_font_family: String,
    /// **What a yank copied, lit for a moment**: nvim's
    /// `vim.hl.on_yank`, 150 ms on the selection's ground. Off, as nvim has
    /// it; `--import lazyvim` turns it on, as LazyVim does. Under vim `yap`
    /// and `yis` copy what was never shown selected.
    pub yank_flash: bool,
    /// **Every other copy of the selected text on the screen, lit**: the
    /// faint ground the search panel gives its other hits, under each place
    /// the visible lines hold the same text — as a substring, so 中国 lights
    /// the 中国 of 中国人. Only while something is selected (a cursor one
    /// character wide is not a selection), and never for a selection of
    /// blanks only, one over a line break, or one longer than 200
    /// characters. With several selections the primary one's text is
    /// looked for. Off.
    pub selection_highlight: bool,
    /// **Whether case tells two copies apart**: `"respect"` (the default),
    /// `"ignore"`, or `"by_place"` — each copy judged where it sits, case
    /// told apart in code (a code file, a fenced code block) and not in
    /// writing (prose, a code file's comments). Latin letters only; 漢字
    /// have no case.
    pub selection_highlight_case: String,
    /// **Simplified and traditional forms as one character** for the copies
    /// lit (書 lights 书), by the search panel's table but not its switch.
    /// Off.
    pub selection_highlight_glyphs: bool,
    /// **Every Markdown and Typst heading is a fold over its section**, all
    /// open at first; off, folds are only those made with `zf`.
    pub heading_folds: bool,
    /// **`Space C` over whole lines in Markdown, Typst or HTML** puts one
    /// pair of marks on lines of their own at the lines' indent; off,
    /// helix's: the marks inline at the first line's start and the last
    /// line's end. Code is helix's either way.
    pub block_comment_lines: bool,
    /// **helix's indent guides** (`[editor.indent-guides]`
    /// there, flattened as `soft_wrap` is): a rule at each level of a code
    /// line's leading blanks. Off, as helix has it. Code files only; never
    /// in body text or the vertical layout.
    pub indent_guides: bool,
    /// The guide's character, one cell wide (helix's `character`).
    pub indent_guides_character: String,
    /// How many outer levels go undrawn (helix's `skip-levels`).
    pub indent_guides_skip_levels: usize,
    /// The guide of the block the cursor is in, a rung darker (as LazyVim's
    /// snacks.indent and mini.indentscope draw it).
    pub indent_guides_scope: bool,
    /// The shell line `:shot` runs to photograph the screen.
    ///
    /// A command rather than a built-in: what「截圖」 means is the window
    /// system's business, not the editor's, and every desktop answers it
    /// differently (`screencapture` on macOS, `grim` on Wayland, `import` on
    /// X11). The default is macOS's, and it takes the terminal's window.
    ///
    /// **`$YUMETE_WINDOW` says which window**: its `CGWindowID`,
    /// found by the editor from the window server's list (the window an
    /// ancestor process owns), and `$YUMETE_WINDOW_RECT` the same window as
    /// `x,y,w,h` for a line that would rather crop the screen. Unset when no
    /// window was found, and then a line that names it is not run at all.
    ///
    /// **`$YUMETE_SHOT` says where the picture goes.** `:shot` leaves it
    /// unset and wants the clipboard; `:shot png` sets it to a path and wants
    /// a file. One line answers both because they differ only in that tail —
    /// the shipped one spends it as `"${YUMETE_SHOT:--c}"`. A line that never
    /// reads `$YUMETE_SHOT` still works for the clipboard, and `:shot png`
    /// says plainly that it did not write the file.
    pub screenshot: String,
    /// What is drawn in a paragraph's opening squares: `"none"` (default),
    /// `"color"`, `"symbol"`.
    pub indent_hint: String,
    /// Which brackets and quotes close themselves as they are typed: `"off"`,
    /// `"minimal"` (the three ASCII brackets), `"basic"` (default, helix's
    /// six), `"full"` (every pair the `m` group knows). Checked and applied by the front end, as `indent_hint` is.
    pub auto_pairs: String,
    /// **How much one `u` takes back of what was typed in Insert**:
    /// `"insert"` (default) the whole run, as vim and helix; `"sentence"` one
    /// sentence, a checkpoint right after each `。` `！` `？`, and after `.`
    /// `!` `?` followed by a space or a line break. Checked and applied by
    /// the front end, as `auto_pairs` is.
    pub undo_steps: String,
    /// The character the `symbol` hint draws in the first of them.
    pub indent_symbol: String,
    /// How a grid's columns are told apart (Feature #157).
    ///
    /// `"off"`, `"color"`, `"line"`, `"line dash"`, `"line double"`. A
    /// wide-columned table reads as a page and wants nothing between its
    /// columns; a 拆分表 of twenty-eight one-character columns reads as a grid
    /// and cannot do without. The file does not say which it is, so the reader
    /// does. Kept as the string the reader wrote — the core owns the meaning.
    pub table_rules: String,
    /// **How the cell under the cursor is marked** in a grid at its top
    /// layer — a text table and the settings page alike: `"wash"` (default)
    /// a faint ground with the cell's two rules in 金, or `"fill"` a 金
    /// ground with the text and the rules in the ink that reads on it.
    pub table_cell: String,
    /// **How many lines a row of a table may take** before its tall cells are
    /// cut, the last line kept ending in `…`. `0` (default) sets no cap. The
    /// row under the cursor is never cut: it opens to its whole height.
    pub table_row_lines: usize,
    /// The key that stands in for a lone-Shift tap when the terminal cannot
    /// report one (#339).
    ///
    /// Lone Shift — 中/ABC — is only visible under the Kitty keyboard
    /// protocol's `REPORT_ALL_KEYS_AS_ESCAPE_CODES`. Apple Terminal has no such
    /// thing, and there the gesture simply does nothing: the only way left is
    /// `:yume abc`, eight keystrokes for a switch a writer makes dozens of
    /// times an hour. This key does exactly what the tap does, by asking yume
    /// the same question, so a rebound Shift follows it.
    ///
    /// `C-<char>`, `A-<char>`, `F1`…`F12`, or `"off"` for no key at all.
    /// Warning: **A legacy terminal cannot tell `C-^` from `C-6`** — both are the one
    /// byte `0x1E` — so those two names, and `C-\`/`C-4`, `C-]`/`C-5`,
    /// `C-_`/`C-7`, are each one key here.
    pub language_key: String,
    /// Whether the word-segmentation overlay is shown at start-up (Feature #24).
    /// On by default so the CJK word grouping is visible. **Not a key of its
    /// own**: the file says `word_mark = "off"`, and
    /// `:word-mark off` turns it off for the session.
    pub show_segmentation: bool,
    /// How readily characters join into words: `strict`, `balanced`, `full`
    /// (Feature #24), the same three `:word-level` names.
    ///
    /// **A level, not a raw weight**: a weight on a scale only the bundled
    /// list has says nothing to a reader and nothing at all to the language
    /// model, which most machines actually segment with.
    pub word_level: yumete_cjk::WordLevel,
    /// How the overlay marks a word — `color`, `ink`, `tint` or `line`, the
    /// same names `:word-mark` takes. In the file `off` is one of them, and
    /// sets [`Self::show_segmentation`] instead.
    pub word_mark: yumete_cjk::WordMark,
    /// Horizontal (default) or vertical layout (Feature #61).
    pub layout: Layout,
    /// 竪排時 `hjkl` 依照行文邏輯還是視覺方向。方向鍵不歸它管。
    pub vertical_keys: yumete_cjk::VerticalKeys,
    /// How many characters fit in one 縱 in vertical layout.
    ///
    /// `0` — the default — means **as many as the window allows**, which is the
    /// same rule the horizontal `measure` follows: how long a column should be
    /// is a decision about the book, and the editor has no business making one
    /// for you. A number here (or `:view-wrap-width n`) is that decision; it is clamped to
    /// 4–64, and the renderer lowers it further when the terminal is short.
    pub zong_length: usize,
    /// How many squares open a paragraph (首行縮進). 0 is none.
    pub indent: usize,
    /// How many pages the vertical page is cut into, one above the other
    /// (段組). 1 to 4, and 1 is none.
    pub pages_vertical: usize,
    /// How many pages the horizontal page is cut into, side by side. 1 to 4.
    pub pages_horizontal: usize,
    /// Whether `yumete` with no file opens again what was open last time.
    /// Off: a bare `yumete` is a new, blank page, and `yumete -r` is last time.
    pub session: bool,
    /// Whether yumete keeps any memory of where it has been:
    /// the line each file was left on, the recent files and projects, and the
    /// session. Off, it neither reads nor writes `places.txt`, `projects.txt`
    /// or `sessions/` — vim's `viminfo=` and Neovim's `shada=""`. Recovery
    /// copies are another matter and keep their own switch.
    pub remember: bool,
    /// **Whether a save keeps a version of the file** — local history,
    /// `:history`. In a book the versions are in `.yumete/history/`; a file
    /// in no book keeps them in the data directory's `history/`. Thinned as
    /// it goes: all of today, one an hour for a week, one a day for sixty
    /// days. On by default; nothing is kept while `remember` is off.
    pub history: bool,
    /// What language the editor says things in: `"auto"` (the default:
    /// the locale's), `"zht"` (繁體), `"zhs"` (简体) or `"en"`.
    pub language: String,
    /// The gap between two 縱, in half-width cells (0–4).
    pub zong_gap: usize,
    /// How many Latin letters before the words of the open files are offered
    /// by themselves: 7, helix's `trigger-length`; 漢字 take half as many,
    /// rounded up. 0 is never (`C-n` still asks). 0 to 20.
    pub word_completion: usize,
    /// **How many completion items show at once**: the word,
    /// code and shell lists alike. 6, as the input method's candidates.
    /// 1 to 20.
    pub completion_page_size: usize,
    /// **Whether the signature float in Insert mode carries documentation
    /// under the signature**: the parameter being filled, whole, then the
    /// first paragraph of the function's; the rest is `Space k`'s. On by
    /// default, as helix's `display-signature-help-docs`; off, the float is
    /// the signature alone.
    pub signature_help_docs: bool,
    /// Whether readings are laid out at all (Feature #65).
    ///
    /// **Off** by default, like every other kind of markup: what is in the file
    /// is what is on the page, until you ask otherwise. `:ruby-on` lays them
    /// out, and 所見即所得 mode lays them out along with everything else.
    pub show_ruby: bool,
    /// The reader's own 用字 groups for `:check-usage` (#233), each line 「甲
    /// 乙」 — the spellings that mean the same thing here, the one to settle
    /// on first.
    ///
    /// The built-in table has 裏/裡 and 為/爲; it cannot have 阿嬌/阿姣,
    /// because a novel's own names are in nobody's 異體字表 and are exactly
    /// what a manuscript slips on over a year.
    pub usage_groups: Vec<String>,
    /// **How many half-width characters share one slot in vertical layout**
    /// (緃中横). `0` is one letter to a row, hung right;
    /// [`TATECHUYOKO_CLASSIC`] is what fits the grid, and up to
    /// [`TATECHUYOKO_MAX`] hangs out into the 行間. Anything above that is
    /// clamped, and `1` is no group at all and reads as `0`.
    ///
    /// **Off out of the box**, so every run of half-width characters is set
    /// the same way on the vertical page until a writer asks for groups. Four
    /// is the top of the range print allows itself — CSS is
    /// `digits <integer [2,4]>`, InDesign's 組數字 is 2/3/4 — and covers the
    /// year and the chapter number.
    pub tatechuyoko: usize,
    /// Whether code in a fence is coloured by its own grammar (#420). On by
    /// default; `:view-code` toggles.
    pub code_highlight: bool,
    /// Whether a quiet `␊` is drawn after the last character of every line
    /// that ends in a line break, so that with soft wrap on a break the writer
    /// typed can be told from a row the window folded (helix's
    /// `whitespace.render.newline`, vim's `listchars=eol:`). Off by default;
    /// `:view-line-breaks` toggles.
    pub show_line_breaks: bool,
    /// Whether 句讀 hang in the margin beside the character they follow rather
    /// than taking a square each (標點旁置). Off by default; `:view-hanging` toggles.
    pub hanging_punctuation: bool,
    /// Whether a paragraph too wide for the terminal continues on the next
    /// screen row (Feature #77). On by default: a Chinese paragraph is one long
    /// line, and unwrapped most of it cannot be seen at all.
    pub soft_wrap: bool,
    /// **存檔時缺的那個行尾補不補**（helix 叫 `insert-final-newline`）。
    ///
    /// 出廠開着，和 vim、helix 一致：vim 的 `'endofline'` 只在 `:set binary` 時算數，
    /// helix 這一格的預設也是 `true`。補的是**那個檔自己的行尾**（CRLF 檔補 `\r\n`），
    /// 而空檔不補——一個只有行尾的檔和一個空檔是兩件事。
    ///
    /// 關掉就回到逐位元組往返：一份故意不帶末尾換行的資料檔，碰它也不會變。
    pub insert_final_newline: bool,
    /// **Which keys may step across a line end**, spelled as vim spells
    /// `whichwrap`: one letter each for `b` (Backspace), `h`, `l`, `<` and `>`
    /// (the arrows) and `~`.
    ///
    /// Warning: **vim 鍵位專用。** helix 没有這個選項——那一邊 `h`/`l` 永遠跨行
    /// （`helix_core::movement::move_horizontal` 走的是整份文本的字素邊界，一道
    /// 行邊界的閘都没有），所以這一格在 helix 鍵位下讀都不讀。
    ///
    /// Warning: **`s` 這一檔没有。** vim 出廠的 `b,s` 裏那個 `s` 是普通模式的空格，
    /// 而空格在這裏是菜單引導鍵。出廠因此是 `b` 而不是 `b,s`——行為與 vim 出廠
    /// 一模一樣，只是不擺一個做不了事的字母。
    pub which_wrap: String,
    /// Whether a recovery copy of each document is kept in the data
    /// directory's `drafts/` while it has unsaved changes (Feature #79). On
    /// by default, and removed on save and on quit, so in an ordinary
    /// session it is never seen.
    pub autosave: bool,
    /// **盤上那一份變了就讀回來**（`:reload-auto`，出廠開着）。
    ///
    /// vim 的 `autoread` 出廠是關的，而那是 1978 年的判斷：那時「檔在你底下變
    /// 了」多半是共享機器上**另一個人**動的。今天這件事幾乎全是自己幹的——切分
    /// 支、rebase、跑一遍格式化、或者另一個窗口開着同一個檔。helix 連這個選項都
    /// 没有，那不是一種設計選擇，是缺一個功能。
    ///
    /// 危險的那一半另有處理（`Editor::disk_tick`）：稿子改過就只說一句、檔被刪
    /// 了不讀也只說一次、時間戳太新就改讀內容再比。
    pub reload_auto: bool,
    /// How wide East-Asian Ambiguous characters — `—` `…` `“” ‘’` `·` — are
    /// drawn (Feature #81, #193). `"auto"` by default, which asks the terminal;
    /// `"wide"` and `"narrow"` say so outright.
    pub ambiguous_width: Ambiguity,
    /// **The columns a faint stripe runs down**, each 1 to 400; empty, the
    /// default, for none. `:rulers` sets them for the session.
    ///
    /// A ground, not a line: a line would take a column of its own, and that
    /// column is one the writing can no longer use.
    pub rulers: Vec<usize>,
    /// The measure a horizontal page is written to, in cells; `0` for none
    /// (Feature #101).
    ///
    /// Everything past it is tinted, which is information even with soft wrap
    /// on: it says this row has run past the length you want your sentences to
    /// be, which is what somebody breaking long sentences by hand is looking
    /// for. No line is drawn: the edge of the tint already is one.
    pub tint_past: usize,
    /// The width to write to, in columns; `0` for the width of the window.
    ///
    /// A measure rather than a mark: unlike `tint_past`, which only says where the
    /// line is, this folds the rows there and leaves the rest of the window as
    /// margin. `:view-wrap-width 50` sets it for one session (Feature #113).
    pub measure: usize,
    /// Whether a page written to a `measure` stands in the middle of the
    /// window — the spare width split into two equal margins, the line
    /// numbers going with the text — rather than against its left edge. On by
    /// default; `:view-centre` toggles. Nothing to centre without a measure.
    pub centre_measure: bool,
    /// Whether every text window and preview keeps its rightmost column for
    /// a scrollbar: a tinted run of cells saying where the page is in the
    /// file, the column blank while the whole file fits. On by default;
    /// `:view-scrollbar` toggles. Off gives the column back to the text.
    pub scrollbar: bool,
    /// Whether each Markdown or Typst window keeps its top row for the path
    /// of the heading the cursor is under: the headings above its line, the
    /// outermost first, shortened to the one row when they are wider. A
    /// click on one goes to it. Previews, zen and code files have no such
    /// row. Off by default; `:view-heading-path` toggles.
    pub heading_path: bool,
    /// **What is typed so far, shown beside the cursor** (the count and keys
    /// of a command not yet finished): `"full"` (default) a bordered panel
    /// under the cursor, `"basic"` a pill in the nearest margin that covers
    /// nothing, `"off"` none — the status line's right end says it either
    /// way. `:view-hud` sets it for the session.
    pub hud: String,
    /// **How long a half-pressed sequence waits before its key menu is
    /// drawn**, in milliseconds: the panel after `空格`, `g`, `z` and the
    /// other groups, and the small box after a count, `f`, `"` or `'`. `0`
    /// draws it at once; below zero (`-1`) never draws it. A fluent sequence
    /// is over before the wait is, so only a reader who pauses sees the menu.
    /// Once up, the next level of the same sequence is drawn at once.
    pub key_menu_delay: i64,
    /// **The kinds of mark the scrollbar carries**, any of `search` (the
    /// lines a search hit, while its count shows), `listing` (the lines of
    /// this file the last listing points at), `selections` (the line each
    /// selection's cursor is on, while there is more than one), `changes`
    /// (what `:view-diff` marks) and `problems` (the language server's
    /// errors and warnings). The first three by default; empty for none.
    /// `:view-scrollbar-marks` turns one at a time.
    pub scrollbar_marks: Vec<String>,
    /// The width `:hard-wrap` fills to when given none, in cells; `0` for
    /// unset, which makes the bare command say so.
    pub hard_wrap: usize,
    /// Whether the status line names the character under the cursor
    /// (Feature #117).
    ///
    /// `冬 U+51AC · CJK Unified Ideographs`, at the right edge. For a writer
    /// setting rare 漢字 this is the difference between "my font is missing
    /// this" and "this is the wrong character"; for a 拆分表 it is the whole
    /// question. Given way to, right end first, when the line is crowded.
    pub char_info: bool,
    /// **Which files show a live count on the status line**:
    /// `"text"` (default: Markdown, plain text, Typst — not code), `"all"`,
    /// `"off"`. Counted by
    /// Word's rule, the same as `:count` and the daily target.
    pub status_count: String,
    /// **How a window without the keys draws its status line**: `"line"`
    /// (default) — the full line in faded ink, naming only the file, `[+]`
    /// and the lock, the mode's place left blank so the name stays put as
    /// the keys move (helix's); `"rule"` — a thin rule with the name and
    /// `[+]` in it, so the one window with a ground is the one with the keys.
    pub inactive_status: String,
    /// **The Unicode alarm** (#252): tint the cells where a
    /// zero-width or bidi control hides, and spaces that are not U+0020.
    pub unicode_alarm: bool,
    /// **Whitespace marks** (VS Code's `renderWhitespace`): a faint glyph in
    /// the cell of a space or a tab. `"off"` (the default), `"boundary"`
    /// (leading and trailing blanks, every tab, and a space next to another
    /// blank — not the one space between two words), `"selection"` (blanks
    /// inside a selection), `"trailing"` (blanks after a line's last other
    /// character), or `"all"`. Only U+0020 and U+0009; the other spaces are
    /// the Unicode alarm's.
    pub whitespace: String,
    /// The mark in a space's cell, one character one cell wide.
    pub whitespace_space_character: String,
    /// The mark in a tab's first cell, one character one cell wide; the
    /// rest of the tab stays blank.
    pub whitespace_tab_character: String,
    /// Whether a search pattern with no capital in it ignores case (#301).
    ///
    /// On: a manuscript is 漢字, which has no case, so nearly every search
    /// takes the insensitive branch for nothing; the 西文 in one is mostly
    /// names and initialisms, and typing the capital is how you ask for those
    /// to be matched exactly. `(?-i)` says it for one pattern.
    pub smart_case: bool,
    /// **The 模糊 switch's starting position** in the search panel.
    ///
    /// 「差不多是這幾個字」 rather than a pattern (`yumete_core::nearby`). Off
    /// out of the box: a search that finds more than you asked for has to be
    /// asked for. The switch is on the panel, and this only says where it
    /// starts — Warning: and never while the panel is replacing, where a loose range
    /// would be replacing characters nobody typed.
    pub fuzzy_search: bool,
    /// Whether the command line sits below the status line (#302).
    ///
    /// It costs one row of the window always — set vertically that is one 字
    /// off every 縱 — and it is where `:` and `/` are typed, where a message
    /// about what just happened lands, and where the keys that finish a
    /// sequence you have begun are listed. Turned off, all three fall back
    /// onto the status line and take turns with the position readout.
    pub command_line: bool,
    /// **The name at the right end of the command line**, quiet. On.
    pub signature: bool,
    /// **A block at each end of the tab line that opens and closes that
    /// side's sidebar** when clicked (on): the mouse's twin of
    /// `C-w e` and `C-w i`, as a tab is of `:b`.
    pub sidebar_buttons: bool,
    /// Whether a 縱 — or a row, across — keeps the lane beside it for readings,
    /// hung 句讀, 着重號, 平仄 and ticks: `never`, `dense`, `loose` or `always`
    /// (`:view-margin`, see [`Margin`]).
    ///
    /// `dense` out of the box: the lane is bought only where something is
    /// written in it, so a terminal's few columns go to the writing. The gap
    /// between 縱 is not one of its jobs: that is `zong_gap`.
    pub margin: Margin,
    /// A tick every `paper_ticks` characters down a 縱; `0` for none
    /// (Feature #102).
    ///
    /// 稿紙 is ruled, and a writer estimates length by it. The vertical page is
    /// already a grid of squares, so this costs one dim cell in a margin that
    /// is otherwise blank — and it is the one thing a horizontal editor has no
    /// equivalent of.
    ///
    /// Off by default, because switching it on gives *every* 縱 a margin —
    /// including the rightmost, which otherwise sits flush against the edge —
    /// and so moves the whole page a column. That is a change to what somebody
    /// is already looking at, and it should be asked for.
    pub paper_ticks: usize,
    /// Which markup the files here are written in, when their names do not say
    /// (Feature #106). Empty means: read the file and decide.
    ///
    /// This is what a per-project `.yumete/config.toml` is for. A novel written
    /// in Typst but filed as `.txt` — chapters pulled in by `#include` — cannot
    /// always be told from prose by reading it: a chapter that is nothing but
    /// writing has no Typst in it to find. One line in the directory settles
    /// the whole manuscript.
    pub syntax: String,
    /// When the tab bar is drawn (Feature #95).
    pub tabs: Tabs,
    /// What stands before a file's name in the pickers, the sidebar and
    /// the tab bar (#1040).
    pub icons: Icons,
}

/// **The screenshot command this machine can actually run**.
///
/// macOS has one program and always has it. On Linux 「screenshot」 is
/// Wayland's, X11's, or the desktop's own, and which of those is installed
/// cannot be known when the binary is built — so the list is walked at start-up
/// and the first one that is on `PATH` wins.
///
/// Warning: **`${YUMETE_SHOT:?}` and not `:-`**: none of these programs can put a
/// picture on the clipboard, so `:shot` with no path has to **fail and say so**
/// rather than look as though it copied one. `sh` prints the name and exits
/// non-zero, which is exactly the report wanted.
///
/// Warning: **The whole screen, not the window.** X11 needs `xdotool` to be told
/// where a window is and Wayland will not say at all; `:shot html` is the way
/// to get exactly one page.
///
/// Warning: **macOS: by window id, not through `System Events`.** Asking
/// `osascript` for the frontmost window's position and size is
/// Accessibility — a permission a terminal is rarely given — and its failure
/// piped into `| tr` succeeds, so `screencapture -R ""` would run anyway.
/// The editor finds the window itself, with no permission,
/// and hands its id over; `-l` takes that one window, so what is in front of
/// it is not in the picture either. Screen Recording for the terminal is all
/// that is left to grant, and the editor names it when it is missing.
fn screenshot_command() -> String {
    if cfg!(target_os = "macos") {
        return "screencapture -x -o -l\"$YUMETE_WINDOW\" \"${YUMETE_SHOT:--c}\"".to_string();
    }
    if !cfg!(target_os = "linux") {
        return String::new();
    }
    const TOOLS: &[(&str, &str)] = &[
        // Wayland
        ("grim", "grim \"${YUMETE_SHOT:?}\""),
        // X11
        ("maim", "maim \"${YUMETE_SHOT:?}\""),
        ("scrot", "scrot -o \"${YUMETE_SHOT:?}\""),
        ("import", "import -window root \"${YUMETE_SHOT:?}\""),
        // the desktops' own
        (
            "gnome-screenshot",
            "gnome-screenshot -f \"${YUMETE_SHOT:?}\"",
        ),
        ("spectacle", "spectacle -b -n -o \"${YUMETE_SHOT:?}\""),
    ];
    first_installed(TOOLS).unwrap_or_default()
}

/// The command of the first `(program, command)` pair whose program is on
/// `PATH` — split out so the list can be tested on a machine that has none of
/// them (this one is a Mac).
fn first_installed(tools: &[(&str, &str)]) -> Option<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    tools
        .iter()
        .find(|(name, _)| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
        .map(|(_, command)| command.to_string())
}

impl Default for EditorConfig {
    fn default() -> Self {
        EditorConfig {
            tab_width: 8,
            indent_width: 4,
            tab_spaces: true,
            line_numbers: LineNumbers::Absolute,
            scrolloff: 5,
            wheel_step: 3,
            mouse: true,
            picker_browse: false,
            mouse_hover: true,
            mouse_hover_text: false,
            mouse_hover_delay: 500,
            line_number_fill: false,
            diff_gutter: true,
            diff_fold: false,
            end_of_line_diagnostics: "off".to_string(),
            modeline: true,
            editorconfig: true,
            maths_preview: true,
            maths_in_place: true,
            preview_fit: "width".to_string(),
            preview_theme: false,
            preview_vertical: true,
            preview_font_family: String::new(),
            yank_flash: false,
            selection_highlight: false,
            selection_highlight_case: "respect".to_string(),
            selection_highlight_glyphs: false,
            heading_folds: true,
            block_comment_lines: true,
            indent_guides: false,
            indent_guides_character: "│".to_string(),
            indent_guides_skip_levels: 0,
            indent_guides_scope: true,
            screenshot: screenshot_command(),
            indent_hint: "none".to_string(),
            auto_pairs: "basic".to_string(),
            undo_steps: "insert".to_string(),
            indent_symbol: "↵".to_string(),
            table_rules: "line dash".to_string(),
            table_cell: "wash".to_string(),
            table_row_lines: 0,
            language_key: "C-\\".to_string(),
            show_segmentation: true,
            word_level: yumete_cjk::WordLevel::default(),
            word_mark: yumete_cjk::WordMark::default(),
            layout: Layout::Horizontal,
            vertical_keys: yumete_cjk::VerticalKeys::default(),
            zong_length: 0,
            indent: 0,
            pages_vertical: 1,
            pages_horizontal: 1,
            session: false,
            remember: true,
            history: true,
            language: "auto".to_string(),
            zong_gap: DEFAULT_ZONG_GAP,
            word_completion: 7,
            completion_page_size: 6,
            signature_help_docs: true,
            show_ruby: false,
            usage_groups: Vec::new(),
            tatechuyoko: 0,
            code_highlight: true,
            show_line_breaks: false,
            hanging_punctuation: false,
            soft_wrap: true,
            insert_final_newline: true,
            which_wrap: "b".to_string(),
            autosave: true,
            reload_auto: true,
            ambiguous_width: Ambiguity::default(),
            syntax: String::new(),
            rulers: Vec::new(),
            tint_past: 0,
            measure: 0,
            centre_measure: true,
            scrollbar: true,
            heading_path: false,
            hud: "full".to_string(),
            key_menu_delay: 500,
            scrollbar_marks: vec![
                "search".to_string(),
                "listing".to_string(),
                "selections".to_string(),
            ],
            hard_wrap: 0,
            char_info: true,
            status_count: "text".to_string(),
            inactive_status: "line".to_string(),
            unicode_alarm: true,
            whitespace: "off".to_string(),
            whitespace_space_character: "\u{22c5}".to_string(),
            whitespace_tab_character: "\u{21e5}".to_string(),
            command_line: true,
            signature: true,
            sidebar_buttons: true,
            smart_case: true,
            fuzzy_search: false,
            margin: Margin::Dense,
            paper_ticks: 0,
            tabs: Tabs::default(),
            icons: Icons::default(),
        }
    }
}

/// When the tab bar showing the open files is drawn (Feature #95).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tabs {
    /// Only when more than one file is open. A row is a row, and a single tab
    /// says nothing that the status line does not already say.
    #[default]
    Auto,
    /// Always, even for one file.
    Always,
    /// Never; the status line says which file this is.
    Never,
}

impl Tabs {
    /// Parse a config value.
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["auto", "always", "never"];

    pub fn parse(value: &str) -> Option<Tabs> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Tabs::Auto),
            "always" | "true" | "on" => Some(Tabs::Always),
            "never" | "false" | "off" => Some(Tabs::Never),
            _ => None,
        }
    }

    /// Whether to draw the bar with `open` files open.
    pub fn showing(self, open: usize) -> bool {
        match self {
            Tabs::Auto => open > 1,
            Tabs::Always => true,
            Tabs::Never => false,
        }
    }
}

/// **What marks a file's type before its name** (#1040): in the file
/// pickers, the sidebar's tree and buffer list, and the tab bar.
///
/// Off by default. A program cannot tell whether the terminal's font has a
/// Nerd glyph — tofu and an icon advance the cursor alike — so the glyphs
/// are something to ask for, and the letters are the answer that every font
/// draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Icons {
    /// Nothing: names only.
    #[default]
    None,
    /// A two-letter tag, `MD` `TY` `RS`: two cells in every font.
    Ascii,
    /// A Nerd Fonts Material Design glyph (`nf-md-*`, plane 15). Never one
    /// from the BMP's private use area, where Yuniversus keeps its 字根.
    Nerd,
}

impl Icons {
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["none", "ascii", "nerd"];

    /// Parse a config value.
    pub fn parse(value: &str) -> Option<Icons> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" | "off" | "false" => Some(Icons::None),
            "ascii" => Some(Icons::Ascii),
            "nerd" => Some(Icons::Nerd),
            _ => None,
        }
    }
}

/// The input method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImeConfig {
    /// Which scheme to start in (方案): `lingming`, `xingchen`, `qingyun`,
    /// `riyue`, `pinyin`. Only 靈明 ships with yumete; the others need their
    /// tables installed in the data directory.
    pub scheme: String,
    /// **Whether yumete starts with the input method on**, in Chinese.
    ///
    /// On loads that scheme's 碼表 at startup, and a session holds the keys
    /// from the moment it has a table (`ImeSession::holding_the_keys` in yumete-ime),
    /// so the first `i` types 漢字: for somebody who mostly writes Chinese.
    /// Off by default: the table waits for `:yume` or `Space z z`, and the
    /// *language model* behind `w` and `b` is loaded either way, because that
    /// is about the words and not about how they are typed.
    pub start: bool,
    /// 上屏方式 — **when** a finished code goes to the page: `"delayed"`
    /// (延遲/頂字), `"unique"` (唯一, also written `auto`), `"fluency"` (整句).
    ///
    /// `None` — the default — leaves the question to the input method, which
    /// answers it per scheme: a 形碼 scheme waits, and 拼音, having no 碼表 to
    /// look a segment up in, is 整句 whatever anybody writes here. The names
    /// are yume's own, so a line written here means the same thing in the
    /// input method's own panel (Feature #209).
    pub commit: Option<String>,
    /// Directories to search for 宇浩 data **before** any of the conventional
    /// ones, in the order written.
    ///
    /// The reader naming the place themselves. Every platform has a convention
    /// and yumete follows several of them (see
    /// [`crate::data_search_dirs`]), but a machine where the tables
    /// live somewhere else — a shared drive, a checkout of the yume repo, a
    /// portable install on a USB stick — has no convention to follow, and
    /// guessing harder is not the answer. `~` is expanded.
    pub data_dirs: Vec<PathBuf>,
    /// Whether yumete may switch the **system's** input method out of the way
    /// while it wants the keys: `"auto"` (the default) or `"keep"`.
    ///
    /// In Normal mode every printable key is a command, so the system's input
    /// method taking the keystroke first is the one thing that must not
    /// happen. Where text is typed it is moved aside **only when yumete can
    /// type 漢字 itself** — the tag the status line stands. With no tag (`:yume
    /// off`, or no 碼表 loaded, which is what `start = false` means) it is left
    /// exactly alone, because otherwise `i` would land somewhere that can type
    /// no Chinese at all.
    ///
    /// `keep` never touches it. Switching the input source is a system-wide
    /// side effect, and a side effect that reaches outside the process should
    /// have a switch — an unusual terminal, a remote session, a keyboard
    /// layout that must not move.
    ///
    /// What `auto` sends is yume's own 模態掛起 signal — the one
    /// `ModalSuspend.swift` was written for and which `yume-mode off`/`on`
    /// carries for helix and vim. Suspended, yume hands every key straight back
    /// to the terminal; it does not switch the input source, does not touch
    /// 中/英, and records which application asked, so a quiet terminal does not
    /// mute the browser.
    ///
    /// Warning: **Not the input source.** Switching the keyboard input source
    /// the way `im-select` does is broken
    /// on macOS: a background process re-selecting an IMK input method fails to
    /// re-engage about one time in three, for 宇浩 and 鼠鬚管 alike, with no
    /// editor and no terminal in the picture. The measurements are in
    /// `yumete_tui::system_ime`.
    pub system: SystemImePolicy,
    /// Whether **other** input methods are switched to English in Normal
    /// mode, and back: `"off"` (the default), `"aside"`, `"aside-and-back"`.
    /// macOS and Linux; never over SSH.
    pub others: OtherImePolicy,
    /// The annotation mode the candidates start in: `"off"`, or the name of
    /// one of [`Self::annotation_modes`]. `/` while typing and
    /// `:yume-annotation` move between them.
    pub annotation: String,
    /// The annotation modes, in the order `/` steps through them: yume's two
    /// (`multi`, `double`) first, then any the config adds, by name.
    pub annotation_modes: Vec<AnnotationMode>,
    /// 字集過濾, by yume's names: `all` (the default), `common`, `tonggui`
    /// (simplified only) or `harmonic` (traditional only).
    pub charset: String,
    /// 字集排序: `original`, `common` (the default), `tonggui` or `harmonic`.
    /// It orders a 形碼 scheme's candidates; 拼音's come from the sentence.
    pub charset_sort: String,
    /// 整句字集軌, first preferred: by default Yume's `tonggui`, `tongfan`,
    /// `tai`, so a 拼音 sentence keeps to one script and the other script is
    /// offered as a sentence of its own. An empty list turns them off.
    pub lanes: Vec<String>,
    /// 單字派 while typing character by character (延遲, 唯一上屏): `both`
    /// (字詞同出, the default), `primary` (主單副詞) or `strict` (嚴格單字).
    pub single_char: String,
    /// 單字派 while typing whole sentences (整句): `strict` by default, as in
    /// Yume — a word in the 碼表 is an edge that outweighs its characters.
    pub sentence_single_char: String,
    /// The words 主單副詞 still shows: any of `two`, `three`, `four`,
    /// `longer` (five and up) and `whitelist` (Yume's 常用詞語白名單). Empty by
    /// default, so 主單副詞 shows single characters and the writer's own words.
    pub word_show: Vec<String>,
    /// Whether what yumete learns while typing is kept (自動調頻, 造詞,
    /// 動態碼長, 固頂). Off by default: yumete reads the Yume app's words,
    /// order and pins and writes nothing. On, what it learns goes to files of
    /// its own under the data directory — never into the app's.
    pub learn: bool,
}

/// The words `[ime] charset` takes.
pub const CHARSET_WORDS: &[&str] = &["all", "common", "tonggui", "harmonic"];
/// The words `[ime] charset_sort` takes.
pub const CHARSET_SORT_WORDS: &[&str] = &["original", "common", "tonggui", "harmonic"];
/// The words `[ime] single_char` and `sentence_single_char` take, yume's own.
pub const SINGLE_CHAR_WORDS: &[&str] = &["both", "primary", "strict"];
/// The words `[editor] scrollbar_marks` takes.
pub const SCROLLBAR_MARK_WORDS: &[&str] =
    &["search", "listing", "selections", "changes", "problems"];
/// The words `[ime] word_show` takes.
pub const WORD_SHOW_WORDS: &[&str] = &["two", "three", "four", "longer", "whitelist"];
/// The charsets a lane may be, yume's named seven.
pub const LANE_WORDS: &[&str] = &[
    "tonggui", "tongfan", "tai", "common", "harmonic", "guji", "gang",
];

/// **One annotation mode**: a name and the fields it shows beside each
/// candidate. yume's own idea: a mode is a set of ticks, and
/// 二重 and 多重 are only the two sets that ship. The engine knows modes by
/// index; the names are the front end's, as they are in yume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationMode {
    pub name: String,
    /// Out of [`ANNOTATION_FIELDS`], in that order. Empty leaves the mode out
    /// of the round: it would draw nothing.
    pub fields: Vec<&'static str>,
}

/// The fields an annotation can show, in the order the engine draws them:
/// 拆分 · 全息拆分 · 編碼 · 拼音 · 簡繁 · 字義 · 字集 · 統一碼. The words are
/// yume's own (`CommentFields::NAMES`), so a mode means the same thing there.
pub const ANNOTATION_FIELDS: [&str; 8] = [
    "chaifen",
    "full_chaifen",
    "code",
    "reading",
    "simp_trad",
    "note",
    "charset",
    "unicode",
];

/// Each field and the message that names it.
const ANNOTATION_FIELD_LABELS: [(&str, &str); 8] = [
    ("chaifen", "annotation.field.chaifen"),
    ("full_chaifen", "annotation.field.full-chaifen"),
    ("code", "annotation.field.code"),
    ("reading", "annotation.field.reading"),
    ("simp_trad", "annotation.field.simp-trad"),
    ("note", "annotation.field.note"),
    ("charset", "annotation.field.charset"),
    ("unicode", "annotation.field.unicode"),
];

/// The message that names a field.
pub fn annotation_field_label(field: &str) -> &'static str {
    ANNOTATION_FIELD_LABELS
        .iter()
        .find(|(name, _)| *name == field)
        .map(|(_, label)| *label)
        .unwrap_or("annotation.field.unicode")
}

/// yume's two modes, as it ships them (`CommentFields::MULTI`, `::DOUBLE`):
/// 多重 is every field but 全息拆分, 二重 the 拆分 and its code.
pub const FACTORY_ANNOTATION_MODES: [(&str, &[&str]); 2] = [
    (
        "multi",
        &[
            "chaifen",
            "code",
            "reading",
            "simp_trad",
            "note",
            "charset",
            "unicode",
        ],
    ),
    ("double", &["chaifen", "code"]),
];

/// The modes before any config has spoken.
pub fn factory_annotation_modes() -> Vec<AnnotationMode> {
    FACTORY_ANNOTATION_MODES
        .iter()
        .map(|(name, fields)| AnnotationMode {
            name: name.to_string(),
            fields: fields.to_vec(),
        })
        .collect()
}

/// Whether a mode may be called this: not `off` or `next` (`:yume-annotation`
/// words), and no dot (the settings panel writes `表.鍵` paths).
pub(crate) fn annotation_name_usable(name: &str) -> bool {
    !matches!(name, "off" | "next") && !name.contains('.') && !name.trim().is_empty()
}

/// `off` and the mode names, as `[ime] annotation` takes them.
pub fn annotation_words(modes: &[AnnotationMode]) -> Vec<String> {
    std::iter::once("off".to_string())
        .chain(modes.iter().map(|m| m.name.clone()))
        .collect()
}

/// `[ime.annotation_modes]` read over the factory modes: a field written by
/// name wins, a mode the factory does not have is added after them, by name.
fn annotation_modes_from(table: &toml::Table) -> Vec<AnnotationMode> {
    let mut modes = factory_annotation_modes();
    for (name, ticks) in table {
        let Some(ticks) = ticks.as_table() else {
            continue;
        };
        if !annotation_name_usable(name) {
            continue;
        }
        let at = match modes.iter().position(|m| &m.name == name) {
            Some(at) => at,
            None => {
                modes.push(AnnotationMode {
                    name: name.clone(),
                    fields: Vec::new(),
                });
                modes.len() - 1
            }
        };
        let mode = &mut modes[at];
        for (field, on) in ticks {
            let (Some(field), Some(on)) = (
                ANNOTATION_FIELDS.iter().find(|f| **f == field.as_str()),
                on.as_bool(),
            ) else {
                continue;
            };
            mode.fields.retain(|f| f != field);
            if on {
                mode.fields.push(field);
            }
        }
        mode.fields
            .sort_by_key(|f| ANNOTATION_FIELDS.iter().position(|g| g == f));
    }
    modes
}

/// Whether yumete may switch the **system's** input method out of the way.
///
/// The word lives here rather than beside the code that acts on it, because
/// it is a word in a config file: the reader that checks it and the reader
/// that obeys it have to agree about the list, and two lists is how a setting
/// comes to be accepted, declared fine, and then quietly ignored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SystemImePolicy {
    /// Move it aside while yumete wants the keys, and put it back.
    #[default]
    Auto,
    /// Never touch it.
    Keep,
}

impl SystemImePolicy {
    /// **Two words and no synonyms.** Anything else reads as `auto` — a typo
    /// must not turn a feature off silently — and [`Self::is_written`] is how
    /// the config reader says so out loud instead.
    pub fn from_config(text: &str) -> Self {
        match text.trim() {
            "keep" => SystemImePolicy::Keep,
            _ => SystemImePolicy::Auto,
        }
    }

    /// Whether the config file's word is one of the two.
    pub fn is_written(text: &str) -> bool {
        matches!(text.trim(), "auto" | "keep")
    }
}

/// **Other input methods** in Normal mode — Squirrel, Sogou, Apple's,
/// Kotoeri, fcitx5, ibus — as against 宇浩, which [`SystemImePolicy`] tells
/// to step aside by its own signal.
///
/// They have no such signal, so the only way to stop them eating `j` is to
/// switch the input source to the plain English layout. Switching *back* is
/// the half that does not work reliably on macOS: a background process
/// re-selecting an IMK input method fails to re-engage about one time in
/// three, with no error (measured; see `yumete_tui::system_ime`). So
/// switching back is its own word, and the default is to touch nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OtherImePolicy {
    /// Never touch them.
    #[default]
    Off,
    /// Switch to English in Normal mode; switching back is the writer's.
    Aside,
    /// Switch to English in Normal mode and back to the one that was on where
    /// text is typed.
    AsideAndBack,
}

/// The words `[ime] others` takes.
pub const OTHER_IME_NAMES: &[&str] = &["off", "aside", "aside-and-back"];

impl OtherImePolicy {
    /// Anything that is not one of the three reads as `off`: a typo must not
    /// start switching the system's input source.
    pub fn from_config(text: &str) -> Self {
        match text.trim() {
            "aside" => OtherImePolicy::Aside,
            "aside-and-back" => OtherImePolicy::AsideAndBack,
            _ => OtherImePolicy::Off,
        }
    }
}

impl Default for ImeConfig {
    fn default() -> Self {
        ImeConfig {
            scheme: "pinyin".to_string(),
            start: false,
            commit: None,
            data_dirs: Vec::new(),
            system: SystemImePolicy::Auto,
            others: OtherImePolicy::Off,
            annotation: "off".to_string(),
            annotation_modes: factory_annotation_modes(),
            charset: "all".to_string(),
            charset_sort: "common".to_string(),
            lanes: ["tonggui", "tongfan", "tai"].map(String::from).to_vec(),
            single_char: "both".to_string(),
            sentence_single_char: "strict".to_string(),
            word_show: Vec::new(),
            learn: false,
        }
    }
}

/// The candidate panel's appearance.
///
/// The colours are **two** values, not thirteen: an ink and a ground, with the
/// shades between them interpolated. That is how Yume's own themes are defined
/// (`yume_core::themes::ink_ladder`) and it is the reason a skin can be changed
/// by editing a pair of numbers rather than a table — the relationships between
/// the shades stay right by construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelConfig {
    /// The characters candidates are numbered with, in order.
    ///
    /// Each has to be **two cells wide**, or the columns come apart — on the
    /// 竪書 panel, `123` puts the number at column 28 and the candidate under
    /// it at 33, five cells adrift, and the box's right wall goes ragged with
    /// it. The full-width digits `１２３` are two
    /// cells, and so are the circled Chinese numerals ㊀㊁㊂; the circled
    /// Arabic ①②③ are East-Asian *ambiguous* and may be drawn either way.
    ///
    /// **Factory is `１２３`**. yume's desktop front end ships
    /// plain numbers, and somebody arriving from it presses `2` and has to
    /// work out that `㊁` is the one they meant. Full-width keeps the column
    /// that a plain `2` would break.
    ///
    /// A value that is too short simply runs out and the rest fall back to
    /// plain digits.
    pub markers: String,
    /// How many candidates a page offers — **6**, which is what every one of
    /// 宇浩's own front ends ships. A reader who knows 「第七個候選」 by where
    /// it sits should find it in the same place here; `:yume-menu-size` moves
    /// it, 1–9.
    pub page_size: usize,
    /// Whether the panel's ring is rounded.
    pub rounded: bool,
    /// Whether the panel is drawn at all (Feature #211).
    pub display: PanelDisplay,
    /// Where the composition in progress is shown, and what it says.
    pub inline_preedit: InlinePreedit,
}

/// **候選面板畫不畫**——yume 管這一格叫「空空如也」。
///
/// yume 自己的前端已經有一個完整的候選面板，而寫小說的那一頁不需要光標邊上再掛一
/// 個：多數按鍵取的是首選，為了選它而攤開九行候選，遮掉的是九行稿子，說的是寫的人
/// 本來就知道的事。所以關得掉，而 `Tab` 照舊能把面板為某一個詞叫出來。
///
/// Warning: **這一格只管面板在不在，不管正在打的那一段寫在哪。** 那是
/// [`InlinePreedit`] 的事，兩件事各走各的，所以「有面板 ＋ 正在打的那一段寫進
/// 正文」這個組合也按得出來。
/// 三種擺法：帶框的那一張、窗口最下面那一行、光標的下一行。
/// 三種都畫得出全部候選，分別只在**擺在哪**與**蓋住什麼**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelDisplay {
    /// 光標邊上那個帶框的候選列表。一條候選一行，拆分與注解都寫得下，代價是
    /// 蓋掉的稿子和候選一樣多。
    #[default]
    Box,
    /// 窗口最下面那一行——`:` 與 `/` 打在的那一行。候選橫着排在上面，稿子
    /// 一行都不少，因為那一行本來就空着。
    Bottom,
    /// 光標的下一行（竪排是光標左邊那一縱）。同底行那一條，只是擺到了眼睛跟
    /// 前，代價是蓋住那一行稿子。
    Inline,
}

impl PanelDisplay {
    /// The name this is written with, in the config file and on the command
    /// line — one word, both places.
    pub fn tag(self) -> &'static str {
        match self {
            PanelDisplay::Box => "box",
            PanelDisplay::Bottom => "bottom",
            PanelDisplay::Inline => "inline",
        }
    }

    /// Read a name, or `None` — an unknown word is a typo, not a fourth mode.
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["box", "bottom", "inline"];

    pub fn parse(word: &str) -> Option<PanelDisplay> {
        match word {
            "box" => Some(PanelDisplay::Box),
            "bottom" => Some(PanelDisplay::Bottom),
            "inline" => Some(PanelDisplay::Inline),
            _ => None,
        }
    }

    /// Whether the candidates are a row (or a 縱) rather than the bordered box.
    ///
    /// The two strip shapes差 only in where the strip is put, so every place
    /// that asks 「one line or a box」 asks this.
    pub fn is_a_strip(self) -> bool {
        self != PanelDisplay::Box
    }
}

/// **正在打的那一段寫在哪、寫什麼**——yume 管這一格叫「內嵌輸入欄」。
///
/// 內嵌的時候候選面板的頭（編碼欄）不畫，那一段直接寫在編輯區裏；寫的可以是
/// 編碼，也可以是首個候選。
///
/// 所以這一格有三檔，而不是一個布爾：不內嵌、內嵌寫編碼、內嵌寫首選。
///
/// Warning: **內嵌寫首選的時候，編碼哪兒都不顯示。** 這是這一檔的本意：正文裏站着的就是
/// 要上屏的那幾個字，看的人讀的是句子，不是碼。要看碼就選 [`InlinePreedit::Composition`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InlinePreedit {
    /// 不內嵌：編碼畫在候選欄的頭上——面板開着是它的第一列，面板關着是命令行
    /// 那一行的左端。
    #[default]
    Off,
    /// 內嵌，寫的是**編碼**。候選欄不再畫編碼那一格。
    Composition,
    /// 內嵌，寫的是**首選**——確切說是高亮那一個，所以移動高亮就是在改正文裏的字。
    Preview,
}

impl InlinePreedit {
    /// The name this is written with, in the config file and on the command
    /// line — one word, both places.
    pub fn tag(self) -> &'static str {
        match self {
            InlinePreedit::Off => "off",
            InlinePreedit::Composition => "composition",
            InlinePreedit::Preview => "preview",
        }
    }

    /// Read a name, or `None` — an unknown word is a typo, not a fourth mode.
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["off", "composition", "preview"];

    pub fn parse(word: &str) -> Option<InlinePreedit> {
        match word {
            "off" => Some(InlinePreedit::Off),
            "composition" => Some(InlinePreedit::Composition),
            "preview" => Some(InlinePreedit::Preview),
            _ => None,
        }
    }

    /// Whether the code is drawn by the candidate bar itself.
    pub fn in_the_panel(self) -> bool {
        self == InlinePreedit::Off
    }
}

impl Default for PanelConfig {
    fn default() -> Self {
        PanelConfig {
            // 帶圈中文數字, which are unambiguously wide.
            markers: "１２３４５６７８９".to_string(),
            page_size: 6,
            rounded: true,
            display: PanelDisplay::Box,
            inline_preedit: InlinePreedit::default(),
        }
    }
}

/// How the status line is set against the page.
///
/// The two answers are the two directions of the palette's own ladder, which
/// runs 墨 → 紙 — **反主題色 → 主題色**. A raised strip steps back toward the
/// ink; a sunken one carries on past the paper.
///
/// Warning: **Reversal is not one of them** — see `draw_status`:
/// a white bar under a dark page is the loudest thing on the screen saying the
/// least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusBar {
    /// A strip one rung off the page — the default. Present without shouting.
    #[default]
    Raised,
    /// A strip **further into the theme's own colour** than the page is —
    /// past 紙, where the ladder has no rung. On a dark theme that is darker
    /// than the writing's ground; on a light theme, lighter. Nothing shouts,
    /// and the bar cannot be mistaken for the page or for a panel.
    Sunken,
}

impl StatusBar {
    /// The names a complaint lists.
    pub const NAMES: &'static [&'static str] = &["raised", "sunken"];

    /// `[theme] status_bar` as written, each name with its two other spellings.
    pub fn parse(word: &str) -> Option<StatusBar> {
        match word.trim().to_ascii_lowercase().as_str() {
            "raised" | "quiet" | "淡" => Some(StatusBar::Raised),
            "sunken" | "deep" | "沉" => Some(StatusBar::Sunken),
            _ => None,
        }
    }
}

/// Whether the editor wears its own colours or the terminal's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ground {
    /// Paint the page: the theme owns both its ink and its ground.
    ///
    /// The default, because **a theme that does not own its ground cannot make
    /// any promise about contrast** — every tint would be measured against a
    /// colour the editor has never seen.
    #[default]
    Paint,
    /// Leave the ground alone and set only the foregrounds, for a reader whose
    /// terminal palette is a decision they have already made.
    Terminal,
}

impl Ground {
    /// The names a complaint lists.
    pub const NAMES: &'static [&'static str] = &["paint", "terminal"];

    /// `[theme] ground` as written, each name with its other spellings.
    pub fn parse(word: &str) -> Option<Ground> {
        match word.trim().to_ascii_lowercase().as_str() {
            "paint" | "theme" | "自己" => Some(Ground::Paint),
            "terminal" | "終端" | "终端" => Some(Ground::Terminal),
            _ => None,
        }
    }
}

/// Which of a theme's two moods is in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Ask the terminal what colour it is and follow it (the default).
    #[default]
    Auto,
    Dark,
    Light,
}

impl Mode {
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["auto", "system", "dark", "light"];

    fn parse(name: &str) -> Option<Mode> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" | "system" | "自動" | "自动" => Some(Mode::Auto),
            "dark" | "深" | "深色" => Some(Mode::Dark),
            "light" | "淺" | "浅" | "淺色" | "浅色" => Some(Mode::Light),
            _ => None,
        }
    }
}

/// A theme's two anchors and every shade between them.
///
/// **A theme is a few numbers, not a table of colours.** Yume's own themes are
/// defined this way — an ink and a paper, with every other shade interpolated
/// along a ladder between them — and it is what lets a skin be retuned by
/// editing a pair of values: the relationships between the shades stay right by
/// construction, and nothing can drift out of agreement with anything else.
///
/// Rungs run `0` (pure ink) to [`rung::PAPER`]. A dark ladder is mixed in
/// **sRGB**, not in linear light: measured over this ladder, sRGB gives a step
/// of 5.8–7.4 L\* across the whole ramp while linear light gives 3.2–16.8,
/// piling nine tenths of the rungs into the light half and then falling off a
/// cliff. The even ramp is the one you can place an interface on.
///
/// Warning: **A light ladder is spaced by contrast instead.** The
/// same sRGB steps that are even on a dark page come out a quarter closer on a
/// light one, in the ratio the eye uses to tell two grounds apart: in sRGB 墨香's
/// selection is 2.16:1 off the paper in dark mood and 1.80:1 in light, and the
/// three grounds that meet in a table (選區、光標行、欄底) fall under 1.24 on
/// any light theme whose text is under about 9:1 — Tokyo Night Light and
/// Catppuccin Latte both. Spacing the light rungs by equal contrast gives light
/// mood the separation dark mood has (2.12:1 for the same selection),
/// so the rungs mean the same thing in both, and any light theme whose text
/// clears about 6.93:1 (1.24 to the ninth) passes, give or take a byte of
/// rounding — Latte, at 7.06:1, passes the gate with 0.006 to spare. Dark ladders
/// stay mixed in sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ladder {
    pub ink: (u8, u8, u8),
    pub paper: (u8, u8, u8),
}

impl Ladder {
    /// One rung: `0` is the ink, `1000` the paper.
    /// One rung. `0` is the ink, [`rung::PAPER`] the paper, and it does not
    /// stop there.
    ///
    /// Warning: **The ladder runs past 紙** (第 90 檔) to [`rung::DEEP`] (第 100 檔):
    /// same straight line, carried on. 紙 is 主題色 and 墨 is 反主題色, so one
    /// step further is *deeper* on a dark theme and *lighter* on a light one —
    /// one idea, not two, and no third colour to name. Channels clamp, so a
    /// theme whose paper is already white simply gets its paper back.
    pub fn step(self, t: u16) -> (u8, u8, u8) {
        if self.light() {
            return self.shift(self.ink, i32::from(t.min(rung::DEEP)));
        }
        let t = t.min(rung::DEEP) as i64;
        let full = rung::PAPER as i64;
        let mix = |a: u8, b: u8| -> u8 {
            let (a, b) = (a as i64, b as i64);
            ((a * full + (b - a) * t + full / 2) / full).clamp(0, 255) as u8
        };
        (
            mix(self.ink.0, self.paper.0),
            mix(self.ink.1, self.paper.1),
            mix(self.ink.2, self.paper.2),
        )
    }

    /// Whether the paper is the lighter end — a light mood, spaced by
    /// contrast rather than by sRGB (see the type's own note).
    pub fn light(self) -> bool {
        luminance(self.paper) > luminance(self.ink)
    }

    /// A colour moved `depth` rungs toward the paper (negative: toward the
    /// ink), on a light ladder.
    ///
    /// Each channel's light, plus the 0.05 of flare the contrast ratio counts,
    /// is carried geometrically from ink to paper, so one rung is the same
    /// ratio wherever it is taken. That is also what makes a shift exact: a
    /// rung moved by `d` lands on the rung `d` away, and a colour that is not
    /// on the ladder (a wash) moves by the same amount a rung would.
    pub fn shift(self, (r, g, b): (u8, u8, u8), depth: i32) -> (u8, u8, u8) {
        let along = f64::from(depth) / f64::from(rung::PAPER);
        let channel = |c: u8, ink: u8, paper: u8| -> u8 {
            let (from, to) = (linear(ink) + FLARE, linear(paper) + FLARE);
            to_srgb((linear(c) + FLARE) * (to / from).powf(along) - FLARE)
        };
        (
            channel(r, self.ink.0, self.paper.0),
            channel(g, self.ink.1, self.paper.1),
            channel(b, self.ink.2, self.paper.2),
        )
    }
}

/// The flare WCAG adds to both sides of a contrast ratio.
const FLARE: f64 = 0.05;

/// Relative luminance, as WCAG measures it.
fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// One sRGB channel, into light.
fn linear(v: u8) -> f64 {
    let v = f64::from(v) / 255.0;
    match v <= 0.04045 {
        true => v / 12.92,
        false => ((v + 0.055) / 1.055).powf(2.4),
    }
}

/// And back, clamped: a shift past either end leaves the cube.
fn to_srgb(v: f64) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = match v <= 0.003_130_8 {
        true => v * 12.92,
        false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
    };
    (v * 255.0).round() as u8
}

pub mod rung {
    //! Where each part of the editor sits on the ladder.
    //!
    //! **The rungs are not evenly useful, and that is what this list encodes.**
    //! Measured against 墨香's own pair: at `t ≤ 350` a colour clears 4.5:1 as ink
    //! on the paper; at `t ≥ 730` ink clears 4.5:1 drawn *on* it. The 38% between
    //! carries nothing — too faint to read, too pale to write on — so nothing here
    //! is placed there except the rules, which are neither.
    //!
    //! **101 檔，第 0 檔是墨（最反主題色），第 100 檔是最主題色。紙在第 90 檔。**
    //!
    //! 底下的數字是 0–10000，**一檔一百步**，所以檔號就是數字除以一百：
    //! `9000` 就是第 90 檔，不必記第二套號。Warning: **檔與檔之間不必等距** ——
    //! 有名字的那十幾檔，值都是量出來的（見每一條自己的說明），不是格子除出來
    //! 的；檔號是給人說話用的（「第 90 檔」比「9000」好記），值是給眼睛用的。
    //!
    //! 一百零一檔裏現在只有十幾檔有名字，其餘空着——**要給某一檔起個名字，
    //! 直接加一條常量就是**，不必先挪別人。一檔一百步，所以像「比表格的底再沉
    //! 一點點」這種量也落得到格子上。
    //!
    //! Warning: **紙不在盡頭。** 紙在第 90 檔，後面十檔留給比紙更主題色的東西。
    //! 紙若是梯子的末端，「比正文再沉一級」就没有地方可以表達——狀態欄只能往墨
    //! 的方向抬，而那是**反主題色**的方向。
    /// **第 15 檔** — the writing, one small step back, for the *other* word in
    /// an alternated pair (`:word-mark ink`, #278).
    ///
    /// Warning: **Not [`ASIDE`].** That rung is 「read this, it is not the prose」 —
    /// a reading, a 拆分, a candidate's number — and at 第 25 it is far enough
    /// back that alternating words on it look like every other word has been
    /// demoted. 分詞 is structure, not rank: 第 15 is distinct enough to tell
    /// without setting the words far apart, and both members of the pair still
    /// read as prose.
    pub const WORD_INK: u16 = 1500; // 第 15 檔
    /// The writing, and anything that *is* the writing: a hung 句讀, the
    /// character a highlight covers.
    pub const TEXT: u16 = 0; // 第 0 檔
    /// **旁註** — read it, but it is not the prose: a reading beside its base,
    /// a 拆分 annotation, a candidate's number, the tag at a panel's foot.
    ///
    /// Warning: **Named for what it is for, not how loud it is** (#462): a name
    /// like `QUIET` invites borrowing on that reading by [`WORD_INK`], where
    /// 「one shade back」 is a different idea entirely.
    /// This one is a *category*: everything on this rung is something the
    /// reader may want and none of it is what the page is about.
    pub const ASIDE: u16 = 2500; // 第 25 檔
    /// **The ruler over a table's columns** — Feature #232.
    ///
    /// Its own rung, and darker than the furniture, because
    /// it is *read* rather than glanced at: `t3g` means counting to the third
    /// number, and a reader counting is reading. Warning: It is drawn on
    /// [`CHROME`], not on the paper — measured there it would be 3.15:1 at
    /// [`FURNITURE`] on the worst of the twenty-one ladders, clearing the 3:1
    /// a border needs and missing the 4.5:1 small text does. At this rung the
    /// worst is 4.36.
    pub const RULER: u16 = 2000; // 第 20 檔
    /// Furniture you read once: line numbers, an unlit tab, a key's label, a
    /// 批注, a page's front matter.
    pub const FURNITURE: u16 = 3500; // 第 35 檔
    /// The markup itself — `**`, `#`, `[]()`. Shown, and set back far enough
    /// that it is never read as a word.
    pub const MARKER: u16 = 4000; // 第 40 檔
    /// A rule: a panel's ring, the sidebar's edge, a 稿紙
    /// tick. Not text and not a ground, and the only thing that belongs in the
    /// middle of the ladder.
    pub const RULE: u16 = 5000; // 第 50 檔
    /// **A scrollbar's thumb** — a window's, a preview's, the completion
    /// list's: a tinted run of cells saying where the view is.
    ///
    /// Warning: **Not [`RULE`].** A thumb on the rule's grey is the same block
    /// as a closed sidebar's — the two cells at each end of the tab line —
    /// and at 第 50 it is the loudest thing in the margin, for what is only a
    /// glance. 第 70 is one shade quieter and still a mark: on
    /// the twenty ladders its worst ratios are 1.54 against the rule, 1.36
    /// against [`BAND`] (the margin a centred page leaves), 1.28 against
    /// [`CHROME`] (a raised status ground, the completion list's), 1.55
    /// against the paper — all Catppuccin Latte, the tightest ladder.
    /// Between [`SELECTION`] and [`HEAD`] it is a different colour from both
    /// (1.16 and 1.07 at worst) without having to be told from them: neither
    /// ground reaches the bar's column.
    pub const SCROLLBAR: u16 = 7000; // 第 70 檔
    /// Chrome: a sidebar, a tab bar, a table's gutter and header, a detail
    /// panel, the status line.
    ///
    /// **Well off the page.** The theme is 墨黑 and grey furniture flattens the
    /// whole screen, which argues for a rung a hair off the page, separated by
    /// its rule and its 金墨 instead. But with the command row *below* the
    /// status line (#302) the last line of the writing touches the bar, and a
    /// ground a hair off the page is 1.03:1: the bar the eye is supposed to
    /// find at the bottom of the window reads as part of the page. A ground
    /// with no rule and no position of its own has to be seen.
    pub const CHROME: u16 = 8100; // 第 81 檔
    /// **空框上寫着的那一句**：搜索面板的「要找什麼」，以及上次搜過的那個詞。
    ///
    /// Warning: **它比旁註、比 markup 都還要退後**。別的提示字是「讀它，只是它不是
    /// 正文」；這一句要的是**看得見、可是一眼就知道那裏没有字**——它畫在輸入框
    /// 的底色上，而那一檔比紙還沉，所以同一個墨在這裏讀起來比在正文上更淡。
    /// 旁註那一檔（第 25 檔）不够灰，看起來還像框裏有個字，而不是提示。
    pub const GUESS: u16 = 8000; // 第 80 檔
    /// A ground that must not shout: a table's alternating columns, its cursor
    /// row, a code fence, a callout, the tint past the measure.
    pub const BAND: u16 = 8400; // 第 84 檔
    /// **The word tint** (分詞著色), and the quietest ground there is.
    ///
    /// Every other ground says 「this block is a different kind of thing」; this
    /// one says 「these two squares belong to the same word」, on *every* line of
    /// the page at once. It is a hair off the paper and carries **no hue at
    /// all** — 朱 washed almost away would put it in the same family as
    /// `==marked==` (朱 washed rather less), and on a dark ground the two would
    /// be the same colour: the reader could not tell a word boundary from a
    /// highlighter.
    pub const WORD_TINT: u16 = 8600; // 第 86 檔
    /// **A scrollbar's track**: the ground of every cell of a window's bar
    /// column, under the thumb's [`SCROLLBAR`] and the marks.
    ///
    /// It says 「this column is the bar, not the page」 even while the file
    /// fits and there is no thumb, so the column a window keeps for its bar
    /// reads as a groove beside the writing and not as a stray margin. It is
    /// the quietest ground on the ladder, two rungs off the paper: quieter
    /// than [`WORD_TINT`], [`BAND`] and [`CHROME`], because it is on every
    /// window all the time and says nothing about the text. The thumb stays
    /// as far from it as from the paper.
    pub const SCROLLBAR_TRACK: u16 = 8800; // 第 88 檔
    /// A band that must be **seen**, because position is not separating it
    /// from the text: the 縱書 number band sits in the text's own columns, the
    /// lit tab sits among the unlit ones, and a table's cursor row sits among
    /// its alternating columns.
    ///
    /// Warning: **第 73, and it cannot go much deeper.** Near the paper end of the
    /// ladder the rungs compress, so this one is pinned by the pair it has to
    /// be told apart from: the cursor's row against the column bands under it.
    /// At 第 75 against [`BAND`]'s 第 84 that pair measures **1.21:1** in
    /// 莫蘭迪's light mood — under the 1.24 the eye needs, and the reader can no
    /// longer see which row they are standing on. 第 73 leaves 1.26:1 at worst.
    /// Those are sRGB-ladder figures; with light ladders spaced by contrast
    /// the tightest pair is Catppuccin Latte's, at 1.25 — see
    /// [`SELECTION`]. `the_grounds_that_meet_are_a_rung_apart` is the test
    /// that says so.
    pub const HEAD: u16 = 7300; // 第 73 檔
    /// A selection: the loudest ground, and still only a ground — the ink on it
    /// is untouched, so a heading inside a selection is still a heading.
    ///
    /// Warning: **第 63, pinned the same way [`HEAD`] is.** A selection inside a
    /// table's cursor row is two grounds one inside the other, and the three
    /// of them — 選區, 光標行, 欄底 — have to stay a visible step apart all the
    /// way up. At 第 65 against `HEAD`'s 第 73 this measures 1.20:1 in 莫蘭迪's
    /// light mood; 第 63 leaves 1.26:1. Those are sRGB-ladder figures: with
    /// light ladders spaced by contrast 莫蘭迪 light has 1.31,
    /// and the tightest pair is **Catppuccin Latte's, at 1.246** — 0.006 over
    /// the gate, with one-dark next at 1.26. Each channel is mixed and then
    /// rounded to a byte, so Latte's per-rung ratio wanders between 1.237 and
    /// 1.249; moving either rung, or Latte's ink or paper by one unit, can
    /// turn the gate red, and Latte is the theme to check first.
    pub const SELECTION: u16 = 6300; // 第 63 檔
    /// The page — **第 90 檔**, not the end of the ladder.
    pub const PAPER: u16 = 9000; // 第 90 檔
    /// **第 85 檔 — what floats over the page.**
    ///
    /// A panel on the paper's own colour, with a rule around it as the only
    /// thing saying where it begins, runs into the prose. A second ring would
    /// cost four cells of content each way; this costs none. Five rungs off
    /// the paper is enough to read as a sheet
    /// lifted off the page, and — being a rung, not a colour — it turns round
    /// by itself on a light theme, where 85 is darker than the paper.
    pub const FLOAT: u16 = 8500; // 第 85 檔
    /// **第 100 檔** — as far into the theme's own colour as the ladder goes.
    ///
    /// The one strip that is not on the page: the status line. On a dark theme
    /// this is deeper than the paper, on a light one lighter — the ladder runs
    /// 墨 → 紙, which is 反主題色 → 主題色, so 「再往主題色走」 is one idea and
    /// not two.
    pub const DEEP: u16 = 10000; // 第 100 檔
}

/// Theme (colour) settings — 【墨香】 and anything shaped like it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeConfig {
    /// What the theme is called. 【墨香】 answers to both spellings.
    pub name: String,
    /// Dark or light, or ask the terminal.
    pub mode: Mode,
    /// Whether the page is painted.
    pub ground: Ground,
    /// How the status line is set against the page.
    pub status_bar: StatusBar,
    /// 墨 and 紙, dark.
    pub dark: Ladder,
    /// 墨 and 紙, light. **Not the dark pair swapped**: the ground goes deeper
    /// and the ink dimmer in the dark, or the page glows at night.
    pub light: Ladder,
    /// 朱 — the red of the reader's brush, and the one colour that is not on
    /// the ladder.
    ///
    /// It says **這裏不對**: a row of the wrong width, a component with no row
    /// of its own, a footnote's mark. Never emphasis, never "here" — "here" is
    /// ink and paper changing places, which costs no colour and survives a
    /// light/dark flip. Warm, because the ground is a warm near-black and the
    /// ink a warm bone, and a cold accent on them reads as a terminal's rather
    /// than a manuscript's.
    pub mark_dark: (u8, u8, u8),
    pub mark_light: (u8, u8, u8),
    /// 金 — the warm one, for what is **not the prose**.
    ///
    /// The page's own ladder runs from a near-white ink to a cool near-black
    /// ground, and everything on it is therefore a grey: prose, a reading, a
    /// marker, a rule. That is what prose should look like, and it leaves the
    /// one thing greys cannot do — saying 「這不是正文」 without shouting. A
    /// heading, a table's header row, the label beside a value in a panel:
    /// warm, against a page that is not, so the eye finds them without
    /// reading. Never 朱, which is for what is *wrong*.
    pub gold_dark: (u8, u8, u8),
    pub gold_light: (u8, u8, u8),
    /// 紫、綠、藍 — **官服品色**, and what they are for (#449).
    ///
    /// With 金 and 朱 as the whole of the page's colour, everything else would
    /// be told apart by being one rung dimmer than the prose. That works for
    /// emphasis, which *is* prose, and fails for the things that are **not
    /// prose at all**: a piece of code, a quotation, an address. Dim reads as
    /// 「less important」, and a run of code is usually the most exact thing on
    /// the line.
    ///
    /// So the page borrows the one ordered colour system Chinese already has —
    /// the ranks of the 官服 — and spends it on 「how binding is this text」:
    ///
    /// | 品 | 色 | 誰 |
    /// | --- | --- | --- |
    /// | 龍袍 | 金 | 標題：寫稿人自己的聲音 |
    /// | 一至三品 | 紫 | 代碼、字面：一個字都不能錯 |
    /// | 四至五品 | 朱 | 這裏不對：腳注、danger、衝突 |
    /// | 六至七品 | 綠 | 引用：別人的話 |
    /// | 八至九品 | 藍 | 鏈接：只是個地址 |
    ///
    /// All three sit **below the prose** in contrast (8.2–9.2:1 against 11.1),
    /// so the writing is still the brightest thing on the page — the prose
    /// itself stays free of hue, and only non-prose takes one.
    pub purple_dark: (u8, u8, u8),
    pub purple_light: (u8, u8, u8),
    pub green_dark: (u8, u8, u8),
    pub green_light: (u8, u8, u8),
    pub azure_dark: (u8, u8, u8),
    pub azure_light: (u8, u8, u8),
    /// 黃 — **皇室, not 龍袍** (#483). The fifth callout wanted a colour and
    /// there was one rank left above 紫: 明黃 is the emperor's and 杏黃 the
    /// princes', so the page's 金 stays the emperor's and this sits under it.
    /// 黃 reads deeper than 金: the same hue within six
    /// degrees, half again the saturation, and twenty-four points of lightness
    /// below, which is what tells the two apart at a glance.
    pub amber_dark: (u8, u8, u8),
    pub amber_light: (u8, u8, u8),
    /// **變調** — the second tone of four of the ranks.
    ///
    /// 金 already had one (黃). Code wanted more hues than five ranks give it,
    /// and spending 朱 on a number would make 「這裏不對」 mean something else as
    /// well — so each rank gets a neighbour: 朱 → 橙, 紫 → 粉, 藍 → 青,
    /// 綠 → 黃綠. **A second tone never takes its rank's job**: 朱 still only
    /// says 「這裏不對」, and 橙 is the number in a fence.
    pub orange_dark: (u8, u8, u8),
    pub orange_light: (u8, u8, u8),
    pub pink_dark: (u8, u8, u8),
    pub pink_light: (u8, u8, u8),
    pub cyan_dark: (u8, u8, u8),
    pub cyan_light: (u8, u8, u8),
    pub lime_dark: (u8, u8, u8),
    pub lime_light: (u8, u8, u8),
    /// Whether a coloured run also gets a **ground** (`:theme-fill`).
    ///
    /// Off, the cleanest look with the least noise: the backtick is itself
    /// the edge. It is drawn, so the run's extent is already on the page and a
    /// ground behind it is a second answer to a question nobody asked. On for
    /// whoever wants the code to sit in a box.
    pub fill: bool,
    /// **How much of its ink a window you are not in keeps**, in percent:
    /// 100 by default, as vim and helix, since every window's status line
    /// already says which one has the keys; lower to fade the others.
    pub inactive: u16,
    /// **How much ink focus mode leaves the paragraphs you are not writing**,
    /// in percent: 50, so the one being written stands out.
    pub focus: u16,
    /// **A theme with no light half** (One Dark). In a light mood
    /// it is drawn dark all the same, and `:theme-mode light` says so.
    pub dark_only: bool,
    /// Colours a theme takes **from somewhere else, exactly** — the code and
    /// the Markdown of a well-known theme — instead of working them out from
    /// its own accents. `None` for every theme that is this editor's own.
    pub pinned: Option<Pinned>,
    /// The light mood's pinned colours, for a borrowed theme that has one
    /// (GitHub). `pinned` is the dark mood's.
    pub pinned_light: Option<Pinned>,
    /// **Hues for the prose's own marks** — bold, italic, each heading level,
    /// a list or task marker — one per mood. `None` marks them by
    /// weight alone, as `bw` and `morandi` do; a borrowed theme's [`Pinned`]
    /// outranks it.
    pub prose_dark: Option<Prose>,
    pub prose_light: Option<Prose>,
}

/// **Bold, italic, headings and list markers in colour.**
///
/// Bold and italic by weight alone, and every heading one gold, follow the
/// rule that writing is not decorated, and read flat beside Catppuccin, whose
/// pink bold is most of the difference. The marks themselves (`**`, `#`)
/// stay the marker grey.
///
/// A theme that sets it also reads Typst's `#` code as tokens and colours a
/// task's box like its list marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prose {
    pub bold: (u8, u8, u8),
    pub italic: (u8, u8, u8),
    /// A run that is both — `***this***`, or `*this*` inside `**bold**`.
    pub bold_italic: (u8, u8, u8),
    /// `#` to `######`.
    pub headings: [(u8, u8, u8); 6],
    pub list_mark: (u8, u8, u8),
}

/// 墨香's, dark. Bold a deep rose and italic a pale one (OKLCH hue 6–8°, a
/// family, ΔE 0.11 apart); bold-italic is the bold's. Both stay 22–24° of hue
/// and ΔE ≥ 0.13 from 朱 (#EC5D4B), which only ever means wrong, and under
/// the prose's 11.1:1 (7.7 and 10.8). Headings run 金 → 橙 → 黃綠, then fade
/// back toward the ink; list markers are a deeper gold.
pub const INK_PROSE_DARK: Prose = Prose {
    bold: (0xEF, 0x91, 0xA6),
    italic: (0xF2, 0xBE, 0xC6),
    bold_italic: (0xEF, 0x91, 0xA6),
    headings: [
        (0xEC, 0xCD, 0x8C),
        (0xEF, 0xAE, 0x7C),
        (0xB7, 0xCE, 0x92),
        (0xC6, 0xBE, 0xA5),
        (0xC1, 0xBA, 0xA5),
        (0xBD, 0xB7, 0xA6),
    ],
    list_mark: (0xD8, 0xBA, 0x79),
};

/// 墨香's, light. The pinks lean to 356–2°, away from 朱 (#B3241B, 29°): on
/// cream the two are nearly as dark as each other, so hue is what tells them
/// apart (27–33°, ΔE ≥ 0.11). Italic stays above 4.5:1 (4.6).
pub const INK_PROSE_LIGHT: Prose = Prose {
    bold: (0x7D, 0x19, 0x4A),
    italic: (0x96, 0x55, 0x68),
    bold_italic: (0x7D, 0x19, 0x4A),
    headings: [
        (0x6F, 0x4B, 0x00),
        (0x96, 0x4D, 0x09),
        (0x52, 0x6E, 0x2A),
        (0x71, 0x61, 0x42),
        (0x74, 0x67, 0x4F),
        (0x79, 0x6D, 0x58),
    ],
    list_mark: (0x73, 0x51, 0x0E),
};

/// **The colours a borrowed theme copies value for value**.
///
/// The page's other colours are worked out from ink, paper and the accents;
/// these are not, because the point of a borrowed theme is that a reader who
/// knows it finds every keyword and every heading where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pinned {
    // Code, one per [`yumete_core::code::Token`] kind.
    pub keyword: (u8, u8, u8),
    pub function: (u8, u8, u8),
    pub function_italic: bool,
    pub builtin_function: (u8, u8, u8),
    pub builtin_function_italic: bool,
    pub types: (u8, u8, u8),
    pub types_italic: bool,
    pub this: (u8, u8, u8),
    pub this_italic: bool,
    pub string: (u8, u8, u8),
    pub escape: (u8, u8, u8),
    pub constant: (u8, u8, u8),
    pub number: (u8, u8, u8),
    pub property: (u8, u8, u8),
    pub parameter: (u8, u8, u8),
    pub parameter_italic: bool,
    pub tag: (u8, u8, u8),
    pub attribute: (u8, u8, u8),
    pub attribute_italic: bool,
    pub comment: (u8, u8, u8),
    pub comment_italic: bool,
    pub plain: (u8, u8, u8),
    pub operator: (u8, u8, u8),
    pub punctuation: (u8, u8, u8),
    // Markdown: each construct, and the marks that open and close it.
    /// A heading and its `#`s, one per level — Tokyo Night fades `#` to
    /// `######` from cyan to grey; the others give all six one.
    pub headings: [(u8, u8, u8); 6],
    /// The `#`s, when they are not the heading's own colour — Gruvbox draws
    /// them punctuation grey at every level.
    pub heading_mark: Option<(u8, u8, u8)>,
    pub bold: (u8, u8, u8),
    pub bold_mark: (u8, u8, u8),
    pub italic: (u8, u8, u8),
    pub italic_mark: (u8, u8, u8),
    pub code: (u8, u8, u8),
    pub code_mark: (u8, u8, u8),
    pub list_mark: (u8, u8, u8),
    /// A list item's own words — Monokai colours `markup.list` whole.
    pub list_text: (u8, u8, u8),
    pub link_text: (u8, u8, u8),
    pub link_italic: bool,
    /// `[` and `]` (and an image's `!`).
    pub link_bracket: (u8, u8, u8),
    /// `(` and `)` around the address.
    pub link_paren: (u8, u8, u8),
    pub link_address: (u8, u8, u8),
    pub quote: (u8, u8, u8),
    pub quote_italic: bool,
    pub quote_mark: (u8, u8, u8),
    pub deleted: (u8, u8, u8),
    pub deleted_mark: (u8, u8, u8),
}

/// **One Dark Pro**, read off `themes/OneDark-Pro.json`.
///
/// Each value is the `tokenColors` rule for the scope beside it. Variables
/// are the text colour: with tree-sitter nearly every name is `@variable`,
/// and One Dark Pro's red for `variable` would turn the page red (helix and
/// Zed draw them in the text colour too).
pub const ONE_DARK_PRO: Pinned = Pinned {
    keyword: (0xC6, 0x78, 0xDD),  // keyword, storage
    function: (0x61, 0xAF, 0xEF), // entity.name.function
    function_italic: false,
    builtin_function: (0x56, 0xB6, 0xC2), // support.function
    builtin_function_italic: false,
    types: (0xE5, 0xC0, 0x7B), // entity.name.type, entity.name.class
    types_italic: false,
    this: (0xE5, 0xC0, 0x7B), // variable.language
    this_italic: false,
    string: (0x98, 0xC3, 0x79),    // string
    escape: (0x56, 0xB6, 0xC2),    // constant.character.escape
    constant: (0xD1, 0x9A, 0x66),  // constant
    number: (0xD1, 0x9A, 0x66),    // constant.numeric
    property: (0xE0, 0x6C, 0x75),  // variable.other.property
    parameter: (0xAB, 0xB2, 0xBF), // variable.parameter: italic, no colour
    parameter_italic: true,
    tag: (0xE0, 0x6C, 0x75),       // entity.name.tag
    attribute: (0xD1, 0x9A, 0x66), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x7F, 0x84, 0x8E), // comment (italic)
    comment_italic: true,
    plain: (0xAB, 0xB2, 0xBF),         // editor.foreground
    operator: (0xAB, 0xB2, 0xBF),      // keyword.operator
    punctuation: (0xAB, 0xB2, 0xBF),   // editor.foreground
    headings: [(0xE0, 0x6C, 0x75); 6], // markup.heading, its `#`
    heading_mark: None,
    bold: (0xD1, 0x9A, 0x66),        // markup.bold
    bold_mark: (0xD1, 0x9A, 0x66),   // punctuation.definition.bold
    italic: (0xC6, 0x78, 0xDD),      // markup.italic
    italic_mark: (0xC6, 0x78, 0xDD), // punctuation.definition.italic
    code: (0x98, 0xC3, 0x79),        // markup.inline.raw
    code_mark: (0xE5, 0xC0, 0x7B),   // punctuation.definition.raw
    list_mark: (0xE5, 0xC0, 0x7B),   // punctuation.definition.list
    list_text: (0xAB, 0xB2, 0xBF),   // no rule for markup.list
    link_text: (0x61, 0xAF, 0xEF),   // string.other.link.title
    link_italic: false,
    link_bracket: (0xE0, 0x6C, 0x75), // punctuation.definition.string
    link_paren: (0xE0, 0x6C, 0x75),   // punctuation.definition.metadata
    link_address: (0xC6, 0x78, 0xDD), // markup.underline.link
    quote: (0x5C, 0x63, 0x70),        // markup.quote, `>` and all
    quote_italic: false,
    quote_mark: (0x5C, 0x63, 0x70),
    deleted: (0xE0, 0x6C, 0x75), // markup.deleted
    deleted_mark: (0xE0, 0x6C, 0x75),
};

/// **GitHub Dark Default**, read off the published extension's
/// `themes/dark-default.json` (github-vscode-theme 6.3.5; MIT,
/// © Primer). The JSON is built at release time, so it is taken from the
/// package, not the repository. Each value is the `tokenColors` rule for the
/// scope beside it.
///
/// Variables are the text colour, as for One Dark Pro: GitHub paints
/// `variable` orange, and with tree-sitter nearly every name is one.
pub const GITHUB_DARK: Pinned = Pinned {
    keyword: (0xFF, 0x7B, 0x72),  // keyword, storage
    function: (0xD2, 0xA8, 0xFF), // entity.name.function
    function_italic: false,
    builtin_function: (0x79, 0xC0, 0xFF), // support
    builtin_function_italic: false,
    types: (0xFF, 0xA6, 0x57), // entity.name
    types_italic: false,
    this: (0x79, 0xC0, 0xFF), // variable.language
    this_italic: false,
    string: (0xA5, 0xD6, 0xFF),    // string
    escape: (0x79, 0xC0, 0xFF),    // constant
    constant: (0x79, 0xC0, 0xFF),  // constant
    number: (0x79, 0xC0, 0xFF),    // constant
    property: (0xE6, 0xED, 0xF3),  // variable.other
    parameter: (0xFF, 0xA6, 0x57), // variable (a parameter is one)
    parameter_italic: false,
    tag: (0x7E, 0xE7, 0x87),       // entity.name.tag
    attribute: (0x79, 0xC0, 0xFF), // entity
    attribute_italic: false,
    comment: (0x8B, 0x94, 0x9E), // comment (upright)
    comment_italic: false,
    plain: (0xE6, 0xED, 0xF3),         // editor.foreground
    operator: (0xFF, 0x7B, 0x72),      // keyword
    punctuation: (0xE6, 0xED, 0xF3),   // no rule
    headings: [(0x79, 0xC0, 0xFF); 6], // markup.heading, `#` and all
    heading_mark: None,
    bold: (0xE6, 0xED, 0xF3), // markup.bold: weight only
    bold_mark: (0xE6, 0xED, 0xF3),
    italic: (0xE6, 0xED, 0xF3), // markup.italic: slant only
    italic_mark: (0xE6, 0xED, 0xF3),
    code: (0x79, 0xC0, 0xFF), // markup.inline.raw, backticks and all
    code_mark: (0x79, 0xC0, 0xFF),
    list_mark: (0xE6, 0xED, 0xF3), // no rule
    list_text: (0xE6, 0xED, 0xF3),
    link_text: (0xA5, 0xD6, 0xFF), // string.other.link
    link_italic: false,
    link_bracket: (0xE6, 0xED, 0xF3), // no rule
    link_paren: (0xE6, 0xED, 0xF3),   // no rule
    link_address: (0xE6, 0xED, 0xF3), // markup.underline: underline only
    quote: (0x7E, 0xE7, 0x87),        // markup.quote, `>` and all
    quote_italic: false,
    quote_mark: (0x7E, 0xE7, 0x87),
    deleted: (0xE6, 0xED, 0xF3), // markup.strikethrough: no colour
    deleted_mark: (0xE6, 0xED, 0xF3),
};

/// **GitHub Light Default**, from `themes/light-default.json` — see
/// [`GITHUB_DARK`].
pub const GITHUB_LIGHT: Pinned = Pinned {
    keyword: (0xCF, 0x22, 0x2E),  // keyword, storage
    function: (0x82, 0x50, 0xDF), // entity.name.function
    function_italic: false,
    builtin_function: (0x05, 0x50, 0xAE), // support
    builtin_function_italic: false,
    types: (0x95, 0x38, 0x00), // entity.name
    types_italic: false,
    this: (0x05, 0x50, 0xAE), // variable.language
    this_italic: false,
    string: (0x0A, 0x30, 0x69),    // string
    escape: (0x05, 0x50, 0xAE),    // constant
    constant: (0x05, 0x50, 0xAE),  // constant
    number: (0x05, 0x50, 0xAE),    // constant
    property: (0x1F, 0x23, 0x28),  // variable.other
    parameter: (0x95, 0x38, 0x00), // variable (a parameter is one)
    parameter_italic: false,
    tag: (0x11, 0x63, 0x29),       // entity.name.tag
    attribute: (0x05, 0x50, 0xAE), // entity
    attribute_italic: false,
    comment: (0x6E, 0x77, 0x81), // comment (upright)
    comment_italic: false,
    plain: (0x1F, 0x23, 0x28),         // editor.foreground
    operator: (0xCF, 0x22, 0x2E),      // keyword
    punctuation: (0x1F, 0x23, 0x28),   // no rule
    headings: [(0x05, 0x50, 0xAE); 6], // markup.heading, `#` and all
    heading_mark: None,
    bold: (0x1F, 0x23, 0x28), // markup.bold: weight only
    bold_mark: (0x1F, 0x23, 0x28),
    italic: (0x1F, 0x23, 0x28), // markup.italic: slant only
    italic_mark: (0x1F, 0x23, 0x28),
    code: (0x05, 0x50, 0xAE), // markup.inline.raw, backticks and all
    code_mark: (0x05, 0x50, 0xAE),
    list_mark: (0x1F, 0x23, 0x28), // no rule
    list_text: (0x1F, 0x23, 0x28),
    link_text: (0x0A, 0x30, 0x69), // string.other.link
    link_italic: false,
    link_bracket: (0x1F, 0x23, 0x28), // no rule
    link_paren: (0x1F, 0x23, 0x28),   // no rule
    link_address: (0x1F, 0x23, 0x28), // markup.underline: underline only
    quote: (0x11, 0x63, 0x29),        // markup.quote, `>` and all
    quote_italic: false,
    quote_mark: (0x11, 0x63, 0x29),
    deleted: (0x1F, 0x23, 0x28), // markup.strikethrough: no colour
    deleted_mark: (0x1F, 0x23, 0x28),
};

/// **Dracula**, read off the published extension's `theme/dracula.json`
/// (theme-dracula 2.25.1; MIT, © Dracula Theme).
///
/// Dracula leans on TextMate's rule merging: `support.function` only says
/// "upright" and takes its cyan from the broader `support`, and the Markdown
/// rules reach into particular nestings (`markup.quote.markdown …`). Each
/// value here is what those rules add up to. A quotation's `>` is the list
/// bullets' cyan (`beginning.punctuation.definition.quote.markdown`), its words
/// italic yellow.
pub const DRACULA: Pinned = Pinned {
    keyword: (0xFF, 0x79, 0xC6),  // keyword, storage
    function: (0x50, 0xFA, 0x7B), // entity.name.function
    function_italic: false,
    builtin_function: (0x8B, 0xE9, 0xFD), // support (cyan) + support.function (upright)
    builtin_function_italic: false,
    types: (0x8B, 0xE9, 0xFD), // entity.name.type (italic)
    types_italic: true,
    this: (0xBD, 0x93, 0xF9), // variable.language (italic)
    this_italic: true,
    string: (0xF1, 0xFA, 0x8C),    // string
    escape: (0xFF, 0x79, 0xC6),    // constant.character.escape
    constant: (0xBD, 0x93, 0xF9),  // constant
    number: (0xBD, 0x93, 0xF9),    // constant
    property: (0xF8, 0xF8, 0xF2),  // variable
    parameter: (0xFF, 0xB8, 0x6C), // variable.parameter (italic)
    parameter_italic: true,
    tag: (0xFF, 0x79, 0xC6),       // entity.name.tag
    attribute: (0x50, 0xFA, 0x7B), // entity.other.attribute-name (italic)
    attribute_italic: true,
    comment: (0x62, 0x72, 0xA4), // comment (upright)
    comment_italic: false,
    plain: (0xF8, 0xF8, 0xF2),         // editor.foreground
    operator: (0xFF, 0x79, 0xC6),      // keyword
    punctuation: (0xF8, 0xF8, 0xF2),   // no rule
    headings: [(0xBD, 0x93, 0xF9); 6], // markup.heading, `#` and all
    heading_mark: None,
    bold: (0xFF, 0xB8, 0x6C), // markup.bold, marks and all
    bold_mark: (0xFF, 0xB8, 0x6C),
    italic: (0xF1, 0xFA, 0x8C), // markup.italic, marks and all
    italic_mark: (0xF1, 0xFA, 0x8C),
    code: (0x50, 0xFA, 0x7B), // markup.inline.raw, backticks and all
    code_mark: (0x50, 0xFA, 0x7B),
    list_mark: (0x8B, 0xE9, 0xFD), // beginning.punctuation.definition.list
    list_text: (0xF8, 0xF8, 0xF2), // no rule
    link_text: (0xFF, 0x79, 0xC6), // string.other.link.title
    link_italic: false,
    link_bracket: (0xF8, 0xF8, 0xF2), // no rule
    link_paren: (0xF8, 0xF8, 0xF2),   // no rule
    link_address: (0x8B, 0xE9, 0xFD), // markup.underline.link
    quote: (0xF1, 0xFA, 0x8C),        // markup.quote (italic)
    quote_italic: true,
    quote_mark: (0x8B, 0xE9, 0xFD), // beginning.punctuation.definition.quote
    deleted: (0xF8, 0xF8, 0xF2),    // markup.strikethrough: no rule
    deleted_mark: (0xF8, 0xF8, 0xF2),
};

/// **Tokyo Night**, read off the published extension's
/// `themes/tokyo-night-color-theme.json` (enkia.tokyo-night 1.1.2; MIT,
/// © Enkia). Each value is what the `tokenColors` rules for
/// the scope beside it add up to.
///
/// Two things set it apart. A name in code is `variable`'s `#C0CAF5`, a step
/// brighter than the text, and kept (unlike One Dark's red it does not turn
/// the page another colour). And every piece of punctuation is
/// `#89DDFF`, so the Markdown marks — a backtick, a bullet, a quotation's `>`,
/// a link's brackets — are that cyan whatever they mark.
///
/// A type is `support.type`'s cyan: a class's own name at `class` is
/// `entity.name`'s `#C0CAF5` there, but most types in a file are uses.
pub const TOKYO_NIGHT: Pinned = Pinned {
    keyword: (0xBB, 0x9A, 0xF7),  // keyword, storage.type
    function: (0x7A, 0xA2, 0xF7), // entity.name.function
    function_italic: false,
    builtin_function: (0x0D, 0xB9, 0xD7), // support.function
    builtin_function_italic: false,
    types: (0x0D, 0xB9, 0xD7), // support.type, support.class
    types_italic: false,
    this: (0xF7, 0x76, 0x8E), // variable.language
    this_italic: false,
    string: (0x9E, 0xCE, 0x6A),    // string
    escape: (0x89, 0xDD, 0xFF),    // constant.character.escape
    constant: (0xFF, 0x9E, 0x64),  // constant.language, constant.other
    number: (0xFF, 0x9E, 0x64),    // constant.numeric
    property: (0x7D, 0xCF, 0xFF),  // variable.other.property
    parameter: (0xE0, 0xAF, 0x68), // variable.parameter
    parameter_italic: false,
    tag: (0xF7, 0x76, 0x8E),       // entity.name.tag
    attribute: (0xBB, 0x9A, 0xF7), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x51, 0x59, 0x7D), // comment (italic)
    comment_italic: true,
    plain: (0xC0, 0xCA, 0xF5),       // variable
    operator: (0x89, 0xDD, 0xFF),    // keyword.operator
    punctuation: (0x89, 0xDD, 0xFF), // punctuation
    headings: [
        (0x89, 0xDD, 0xFF), // heading.1.markdown, `#` and all
        (0x61, 0xBD, 0xF2), // heading.2.markdown
        (0x7A, 0xA2, 0xF7), // heading.3.markdown
        (0x6D, 0x91, 0xDE), // heading.4.markdown
        (0x9A, 0xA5, 0xCE), // heading.5.markdown
        (0x74, 0x7C, 0xA1), // heading.6.markdown
    ],
    heading_mark: None,
    bold: (0xC0, 0xCA, 0xF5), // markup.bold, marks and all
    bold_mark: (0xC0, 0xCA, 0xF5),
    italic: (0xC0, 0xCA, 0xF5), // markup.italic, marks and all
    italic_mark: (0xC0, 0xCA, 0xF5),
    code: (0x89, 0xDD, 0xFF),      // markup.inline.raw.string.markdown
    code_mark: (0x89, 0xDD, 0xFF), // punctuation
    list_mark: (0x89, 0xDD, 0xFF), // punctuation
    list_text: (0xA9, 0xB1, 0xD6), // no rule
    link_text: (0x73, 0xDA, 0xCA), // string.other.link
    link_italic: false,
    link_bracket: (0x89, 0xDD, 0xFF), // punctuation
    link_paren: (0x89, 0xDD, 0xFF),   // punctuation
    link_address: (0x73, 0xDA, 0xCA), // markup.underline.link
    quote: (0xA9, 0xB1, 0xD6),        // markup.quote: italic, no colour
    quote_italic: true,
    quote_mark: (0x89, 0xDD, 0xFF),   // punctuation
    deleted: (0xA9, 0xB1, 0xD6),      // markup.strikethrough: no rule
    deleted_mark: (0x89, 0xDD, 0xFF), // punctuation
};

/// **Tokyo Night Light**, from `themes/tokyo-night-light-color-theme.json` —
/// see [`TOKYO_NIGHT`]. The same rules, in darker inks.
pub const TOKYO_NIGHT_LIGHT: Pinned = Pinned {
    keyword: (0x65, 0x35, 0x9D),  // keyword, storage.type
    function: (0x29, 0x59, 0xAA), // entity.name.function
    function_italic: false,
    builtin_function: (0x00, 0x6C, 0x86), // support.function
    builtin_function_italic: false,
    types: (0x00, 0x6C, 0x86), // support.type, support.class
    types_italic: false,
    this: (0x8C, 0x43, 0x51), // variable.language
    this_italic: false,
    string: (0x38, 0x5F, 0x0D),    // string
    escape: (0x36, 0x3C, 0x4D),    // constant.character.escape
    constant: (0x96, 0x50, 0x27),  // constant.language, constant.other
    number: (0x96, 0x50, 0x27),    // constant.numeric
    property: (0x0F, 0x4B, 0x6E),  // variable.other.property
    parameter: (0x8F, 0x5E, 0x15), // variable.parameter
    parameter_italic: false,
    tag: (0x8C, 0x43, 0x51),       // entity.name.tag
    attribute: (0x65, 0x35, 0x9D), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x88, 0x8B, 0x94), // comment (italic)
    comment_italic: true,
    plain: (0x34, 0x3B, 0x58),       // variable
    operator: (0x00, 0x6C, 0x86),    // keyword.operator
    punctuation: (0x00, 0x6C, 0x86), // punctuation
    headings: [
        (0x36, 0x3C, 0x4D), // heading.1.markdown, `#` and all
        (0x0F, 0x4B, 0x6E), // heading.2.markdown
        (0x29, 0x59, 0xAA), // heading.3.markdown
        (0x39, 0x5B, 0x96), // heading.4.markdown
        (0x40, 0x43, 0x4F), // heading.5.markdown
        (0x74, 0x7C, 0xA1), // heading.6.markdown
    ],
    heading_mark: None,
    bold: (0x34, 0x3B, 0x58), // markup.bold, marks and all
    bold_mark: (0x34, 0x3B, 0x58),
    italic: (0x34, 0x3B, 0x58), // markup.italic, marks and all
    italic_mark: (0x34, 0x3B, 0x58),
    code: (0x36, 0x3C, 0x4D),      // markup.inline.raw.string.markdown
    code_mark: (0x00, 0x6C, 0x86), // punctuation
    list_mark: (0x00, 0x6C, 0x86), // punctuation
    list_text: (0x34, 0x3B, 0x59), // no rule
    link_text: (0x33, 0x63, 0x5C), // string.other.link
    link_italic: false,
    link_bracket: (0x00, 0x6C, 0x86), // punctuation
    link_paren: (0x00, 0x6C, 0x86),   // punctuation
    link_address: (0x33, 0x63, 0x5C), // markup.underline.link
    quote: (0x34, 0x3B, 0x59),        // markup.quote: italic, no colour
    quote_italic: true,
    quote_mark: (0x00, 0x6C, 0x86),   // punctuation
    deleted: (0x34, 0x3B, 0x59),      // markup.strikethrough: no rule
    deleted_mark: (0x00, 0x6C, 0x86), // punctuation
};

/// **Catppuccin Mocha**, read off the published extension's
/// `themes/mocha.json` (Catppuccin.catppuccin-vsc 3.19.0; MIT,
/// © Catppuccin). Each value is what the `tokenColors` rules for the scope
/// beside it add up to.
///
/// Functions, built-in functions, types, `self` and parameters are italic, as
/// the extension draws them. A type is `entity.name.type`'s yellow, which is
/// what a type's uses are in Rust and TypeScript; Python's built-in `int` is
/// `support.type`'s mauve there, and the grammar here does not tell them apart.
/// Each heading level has its own colour, red at `#` through to lavender.
pub const CATPPUCCIN_MOCHA: Pinned = Pinned {
    keyword: (0xCB, 0xA6, 0xF7),  // keyword, storage.type
    function: (0x89, 0xB4, 0xFA), // entity.name.function (italic)
    function_italic: true,
    builtin_function: (0xFA, 0xB3, 0x87), // support.function (italic)
    builtin_function_italic: true,
    types: (0xF9, 0xE2, 0xAF), // entity.name.type (italic)
    types_italic: true,
    this: (0xF3, 0x8B, 0xA8), // variable.language (italic)
    this_italic: true,
    string: (0xA6, 0xE3, 0xA1),    // string
    escape: (0xF5, 0xC2, 0xE7),    // constant.character.escape
    constant: (0xFA, 0xB3, 0x87),  // constant.language, constant.other
    number: (0xFA, 0xB3, 0x87),    // constant.numeric
    property: (0xCD, 0xD6, 0xF4),  // variable.other.property
    parameter: (0xEB, 0xA0, 0xAC), // variable.parameter (italic)
    parameter_italic: true,
    tag: (0x89, 0xB4, 0xFA),       // entity.name.tag
    attribute: (0xF9, 0xE2, 0xAF), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x93, 0x99, 0xB2), // comment (italic)
    comment_italic: true,
    plain: (0xCD, 0xD6, 0xF4),       // variable.other.readwrite
    operator: (0x94, 0xE2, 0xD5),    // keyword.operator
    punctuation: (0x93, 0x99, 0xB2), // punctuation
    headings: [
        (0xF3, 0x8B, 0xA8), // heading.1.markdown, `#` and all
        (0xFA, 0xB3, 0x87), // heading.2.markdown
        (0xF9, 0xE2, 0xAF), // heading.3.markdown
        (0xA6, 0xE3, 0xA1), // heading.4.markdown
        (0x74, 0xC7, 0xEC), // heading.5.markdown
        (0xB4, 0xBE, 0xFE), // heading.6.markdown
    ],
    heading_mark: None,
    bold: (0xF3, 0x8B, 0xA8),        // markup.bold
    bold_mark: (0x93, 0x99, 0xB2),   // punctuation
    italic: (0xF3, 0x8B, 0xA8),      // markup.italic
    italic_mark: (0x93, 0x99, 0xB2), // punctuation
    code: (0xA6, 0xE3, 0xA1),        // markup.inline.raw, backticks and all
    code_mark: (0xA6, 0xE3, 0xA1),
    list_mark: (0x94, 0xE2, 0xD5), // punctuation.definition.list.begin
    list_text: (0xCD, 0xD6, 0xF4), // no rule
    link_text: (0xB4, 0xBE, 0xFE), // string.other.link.title
    link_italic: false,
    link_bracket: (0xB4, 0xBE, 0xFE), // punctuation.definition.link.title
    link_paren: (0x93, 0x99, 0xB2),   // punctuation
    link_address: (0x89, 0xB4, 0xFA), // markup.underline.link
    quote: (0xF5, 0xC2, 0xE7),        // markup.quote, no italic
    quote_italic: false,
    quote_mark: (0xF5, 0xC2, 0xE7), // punctuation.definition.quote.begin
    deleted: (0xA6, 0xAD, 0xC8),    // markup.strikethrough
    deleted_mark: (0x93, 0x99, 0xB2), // punctuation
};

/// **Catppuccin Latte**, from `themes/latte.json` — see [`CATPPUCCIN_MOCHA`].
/// The same rules, in Latte's colours.
pub const CATPPUCCIN_LATTE: Pinned = Pinned {
    keyword: (0x88, 0x39, 0xEF),  // keyword, storage.type
    function: (0x1E, 0x66, 0xF5), // entity.name.function (italic)
    function_italic: true,
    builtin_function: (0xFE, 0x64, 0x0B), // support.function (italic)
    builtin_function_italic: true,
    types: (0xDF, 0x8E, 0x1D), // entity.name.type (italic)
    types_italic: true,
    this: (0xD2, 0x0F, 0x39), // variable.language (italic)
    this_italic: true,
    string: (0x40, 0xA0, 0x2B),    // string
    escape: (0xEA, 0x76, 0xCB),    // constant.character.escape
    constant: (0xFE, 0x64, 0x0B),  // constant.language, constant.other
    number: (0xFE, 0x64, 0x0B),    // constant.numeric
    property: (0x4C, 0x4F, 0x69),  // variable.other.property
    parameter: (0xE6, 0x45, 0x53), // variable.parameter (italic)
    parameter_italic: true,
    tag: (0x1E, 0x66, 0xF5),       // entity.name.tag
    attribute: (0xDF, 0x8E, 0x1D), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x7C, 0x7F, 0x93), // comment (italic)
    comment_italic: true,
    plain: (0x4C, 0x4F, 0x69),       // variable.other.readwrite
    operator: (0x17, 0x92, 0x99),    // keyword.operator
    punctuation: (0x7C, 0x7F, 0x93), // punctuation
    headings: [
        (0xD2, 0x0F, 0x39), // heading.1.markdown, `#` and all
        (0xFE, 0x64, 0x0B), // heading.2.markdown
        (0xDF, 0x8E, 0x1D), // heading.3.markdown
        (0x40, 0xA0, 0x2B), // heading.4.markdown
        (0x20, 0x9F, 0xB5), // heading.5.markdown
        (0x72, 0x87, 0xFD), // heading.6.markdown
    ],
    heading_mark: None,
    bold: (0xD2, 0x0F, 0x39),        // markup.bold
    bold_mark: (0x7C, 0x7F, 0x93),   // punctuation
    italic: (0xD2, 0x0F, 0x39),      // markup.italic
    italic_mark: (0x7C, 0x7F, 0x93), // punctuation
    code: (0x40, 0xA0, 0x2B),        // markup.inline.raw, backticks and all
    code_mark: (0x40, 0xA0, 0x2B),
    list_mark: (0x17, 0x92, 0x99), // punctuation.definition.list.begin
    list_text: (0x4C, 0x4F, 0x69), // no rule
    link_text: (0x72, 0x87, 0xFD), // string.other.link.title
    link_italic: false,
    link_bracket: (0x72, 0x87, 0xFD), // punctuation.definition.link.title
    link_paren: (0x7C, 0x7F, 0x93),   // punctuation
    link_address: (0x1E, 0x66, 0xF5), // markup.underline.link
    quote: (0xEA, 0x76, 0xCB),        // markup.quote, no italic
    quote_italic: false,
    quote_mark: (0xEA, 0x76, 0xCB), // punctuation.definition.quote.begin
    deleted: (0x6C, 0x6F, 0x85),    // markup.strikethrough
    deleted_mark: (0x7C, 0x7F, 0x93), // punctuation
};

/// **Gruvbox Dark (Medium)**, read off the published extension's
/// `themes/gruvbox-dark-medium.json` (jdinhlife.gruvbox 1.29.1; MIT,
/// © 2017 JD). Each value is what the `tokenColors` rules for the scope
/// beside it add up to.
///
/// One departure: the extension paints every
/// `variable` blue — names, parameters, fields, `self` — which turns most of
/// a page of code blue; the original vim Gruvbox and helix leave them in the
/// text colour, and so does this. A heading's `#`s are punctuation grey at
/// every level while its title goes red, orange, yellow, green, blue, purple.
pub const GRUVBOX_DARK: Pinned = Pinned {
    keyword: (0xFB, 0x49, 0x34),  // keyword, storage.type
    function: (0x8E, 0xC0, 0x7C), // entity.name.function
    function_italic: false,
    builtin_function: (0xFE, 0x80, 0x19), // support.function
    builtin_function_italic: false,
    types: (0xFA, 0xBD, 0x2F), // entity.name.type, support.type
    types_italic: false,
    this: (0xEB, 0xDB, 0xB2), // variable: the text colour (see above)
    this_italic: false,
    string: (0xB8, 0xBB, 0x26),    // string
    escape: (0xD3, 0x86, 0x9B),    // constant
    constant: (0xD3, 0x86, 0x9B),  // constant
    number: (0xD3, 0x86, 0x9B),    // constant
    property: (0xEB, 0xDB, 0xB2),  // variable.other: the text colour
    parameter: (0xEB, 0xDB, 0xB2), // variable.parameter: the text colour
    parameter_italic: false,
    tag: (0x8E, 0xC0, 0x7C),       // entity.name.tag (bold)
    attribute: (0xFA, 0xBD, 0x2F), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x92, 0x83, 0x74), // comment (italic)
    comment_italic: true,
    plain: (0xEB, 0xDB, 0xB2),       // variable: the text colour
    operator: (0x8E, 0xC0, 0x7C),    // keyword.operator
    punctuation: (0xA8, 0x99, 0x84), // punctuation
    headings: [
        (0xFB, 0x49, 0x34), // heading.1.markdown
        (0xFE, 0x80, 0x19), // heading.2.markdown
        (0xFA, 0xBD, 0x2F), // heading.3.markdown
        (0xB8, 0xBB, 0x26), // heading.4.markdown
        (0x83, 0xA5, 0x98), // heading.5.markdown
        (0xD3, 0x86, 0x9B), // heading.6.markdown
    ],
    heading_mark: Some((0xA8, 0x99, 0x84)), // punctuation, every level
    bold: (0xFE, 0x80, 0x19),               // markup.bold
    bold_mark: (0xA8, 0x99, 0x84),          // punctuation
    italic: (0xEB, 0xDB, 0xB2),             // markup.italic: no colour
    italic_mark: (0xA8, 0x99, 0x84),        // punctuation
    code: (0x8E, 0xC0, 0x7C),               // markup.inline.raw
    code_mark: (0xA8, 0x99, 0x84),          // punctuation
    list_mark: (0xA8, 0x99, 0x84),          // punctuation
    list_text: (0xEB, 0xDB, 0xB2),          // no rule
    link_text: (0x92, 0x83, 0x74),          // string.other.link.title (underlined)
    link_italic: false,
    link_bracket: (0xA8, 0x99, 0x84), // punctuation
    link_paren: (0xA8, 0x99, 0x84),   // punctuation
    link_address: (0xD3, 0x86, 0x9B), // markup.underline.link
    quote: (0xEB, 0xDB, 0xB2),        // markup.quote: no rule
    quote_italic: false,
    quote_mark: (0xA8, 0x99, 0x84),   // punctuation
    deleted: (0xEB, 0xDB, 0xB2),      // markup.strikethrough: no rule
    deleted_mark: (0xA8, 0x99, 0x84), // punctuation
};

/// **Gruvbox Light (Medium)**, from `themes/gruvbox-light-medium.json` — see
/// [`GRUVBOX_DARK`]. The same rules, in the light palette.
pub const GRUVBOX_LIGHT: Pinned = Pinned {
    keyword: (0x9D, 0x00, 0x06),  // keyword, storage.type
    function: (0x42, 0x7B, 0x58), // entity.name.function
    function_italic: false,
    builtin_function: (0xAF, 0x3A, 0x03), // support.function
    builtin_function_italic: false,
    types: (0xB5, 0x76, 0x14), // entity.name.type, support.type
    types_italic: false,
    this: (0x3C, 0x38, 0x36), // variable: the text colour (see above)
    this_italic: false,
    string: (0x79, 0x74, 0x0E),    // string
    escape: (0x8F, 0x3F, 0x71),    // constant
    constant: (0x8F, 0x3F, 0x71),  // constant
    number: (0x8F, 0x3F, 0x71),    // constant
    property: (0x3C, 0x38, 0x36),  // variable.other: the text colour
    parameter: (0x3C, 0x38, 0x36), // variable.parameter: the text colour
    parameter_italic: false,
    tag: (0x42, 0x7B, 0x58),       // entity.name.tag (bold)
    attribute: (0xB5, 0x76, 0x14), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x92, 0x83, 0x74), // comment (italic)
    comment_italic: true,
    plain: (0x3C, 0x38, 0x36),       // variable: the text colour
    operator: (0x42, 0x7B, 0x58),    // keyword.operator
    punctuation: (0x7C, 0x6F, 0x64), // punctuation
    headings: [
        (0x9D, 0x00, 0x06), // heading.1.markdown
        (0xAF, 0x3A, 0x03), // heading.2.markdown
        (0xB5, 0x76, 0x14), // heading.3.markdown
        (0x79, 0x74, 0x0E), // heading.4.markdown
        (0x07, 0x66, 0x78), // heading.5.markdown
        (0x8F, 0x3F, 0x71), // heading.6.markdown
    ],
    heading_mark: Some((0x7C, 0x6F, 0x64)), // punctuation, every level
    bold: (0xAF, 0x3A, 0x03),               // markup.bold
    bold_mark: (0x7C, 0x6F, 0x64),          // punctuation
    italic: (0x3C, 0x38, 0x36),             // markup.italic: no colour
    italic_mark: (0x7C, 0x6F, 0x64),        // punctuation
    code: (0x42, 0x7B, 0x58),               // markup.inline.raw
    code_mark: (0x7C, 0x6F, 0x64),          // punctuation
    list_mark: (0x7C, 0x6F, 0x64),          // punctuation
    list_text: (0x3C, 0x38, 0x36),          // no rule
    link_text: (0x92, 0x83, 0x74),          // string.other.link.title (underlined)
    link_italic: false,
    link_bracket: (0x7C, 0x6F, 0x64), // punctuation
    link_paren: (0x7C, 0x6F, 0x64),   // punctuation
    link_address: (0x8F, 0x3F, 0x71), // markup.underline.link
    quote: (0x3C, 0x38, 0x36),        // markup.quote: no rule
    quote_italic: false,
    quote_mark: (0x7C, 0x6F, 0x64),   // punctuation
    deleted: (0x3C, 0x38, 0x36),      // markup.strikethrough: no rule
    deleted_mark: (0x7C, 0x6F, 0x64), // punctuation
};

/// **Monokai, as VS Code ships it**, read off
/// `extensions/theme-monokai/themes/monokai-color-theme.json`.
///
/// VS Code's is "based on the original Monokai" (Wimer Hazenberg's TextMate
/// theme, 2006) by way of Colorsublime; both are MIT. Each value is the
/// `tokenColors` rule for the scope beside it. Markdown's `markup.*` rules
/// cover a whole construct, marks included, and `markup.list` the whole item.
/// The theme sets no error colour, so VS Code's own `#F14C4C` is the 朱.
///
/// Where its grammar and ours part, the commoner case is taken: `def` and
/// `fn` are `storage.type` (cyan, italic) to VS Code and `@keyword` to us, so
/// they are keyword pink; a field is `variable.other.property` (the text
/// colour), though a JSON key is cyan there.
pub const MONOKAI: Pinned = Pinned {
    keyword: (0xF9, 0x26, 0x72),  // keyword, storage
    function: (0xA6, 0xE2, 0x2E), // entity.name.function
    function_italic: false,
    builtin_function: (0x66, 0xD9, 0xEF), // support.function
    builtin_function_italic: false,
    types: (0x66, 0xD9, 0xEF), // support.type (italic)
    types_italic: true,
    this: (0xFD, 0x97, 0x1F), // variable.language
    this_italic: false,
    string: (0xE6, 0xDB, 0x74),    // string
    escape: (0xAE, 0x81, 0xFF),    // constant.character
    constant: (0xAE, 0x81, 0xFF),  // constant.language
    number: (0xAE, 0x81, 0xFF),    // constant.numeric
    property: (0xF8, 0xF8, 0xF2),  // variable.other.property
    parameter: (0xFD, 0x97, 0x1F), // variable.parameter (italic)
    parameter_italic: true,
    tag: (0xF9, 0x26, 0x72),       // entity.name.tag
    attribute: (0xA6, 0xE2, 0x2E), // entity.other.attribute-name
    attribute_italic: false,
    comment: (0x88, 0x84, 0x6F), // comment (upright)
    comment_italic: false,
    plain: (0xF8, 0xF8, 0xF2),         // editor.foreground
    operator: (0xF9, 0x26, 0x72),      // keyword.operator
    punctuation: (0xF8, 0xF8, 0xF2),   // no rule
    headings: [(0xA6, 0xE2, 0x2E); 6], // markup.heading, `#` and all
    heading_mark: None,
    bold: (0x66, 0xD9, 0xEF), // markup.bold, marks and all
    bold_mark: (0x66, 0xD9, 0xEF),
    italic: (0x66, 0xD9, 0xEF), // markup.italic, marks and all
    italic_mark: (0x66, 0xD9, 0xEF),
    code: (0xFD, 0x97, 0x1F), // markup.inline.raw, backticks and all
    code_mark: (0xFD, 0x97, 0x1F),
    list_mark: (0xE6, 0xDB, 0x74), // markup.list
    list_text: (0xE6, 0xDB, 0x74),
    link_text: (0xE6, 0xDB, 0x74), // string.other.link
    link_italic: false,
    link_bracket: (0xF8, 0xF8, 0xF2), // no rule
    link_paren: (0xF8, 0xF8, 0xF2),   // no rule
    link_address: (0xF8, 0xF8, 0xF2), // markup.underline.link: no rule
    quote: (0xF9, 0x26, 0x72),        // markup.quote, `>` and all
    quote_italic: false,
    quote_mark: (0xF9, 0x26, 0x72),
    deleted: (0xF8, 0xF8, 0xF2), // markup.strikethrough: no colour
    deleted_mark: (0xF8, 0xF8, 0xF2),
};

impl ThemeConfig {
    /// **What a `[theme]` colour key gives in this theme**: `ink` the dark
    /// ladder's ink, `gold_light` the light mood's gold; `None` for a key
    /// that is not one of the twenty-four.
    pub fn colour(&self, key: &str) -> Option<(u8, u8, u8)> {
        Some(match key {
            "ink" => self.dark.ink,
            "paper" => self.dark.paper,
            "ink_light" => self.light.ink,
            "paper_light" => self.light.paper,
            "mark" => self.mark_dark,
            "mark_light" => self.mark_light,
            "gold" => self.gold_dark,
            "gold_light" => self.gold_light,
            "purple" => self.purple_dark,
            "purple_light" => self.purple_light,
            "green" => self.green_dark,
            "green_light" => self.green_light,
            "azure" => self.azure_dark,
            "azure_light" => self.azure_light,
            "amber" => self.amber_dark,
            "amber_light" => self.amber_light,
            "orange" => self.orange_dark,
            "orange_light" => self.orange_light,
            "pink" => self.pink_dark,
            "pink_light" => self.pink_light,
            "cyan" => self.cyan_dark,
            "cyan_light" => self.cyan_light,
            "lime" => self.lime_dark,
            "lime_light" => self.lime_light,
            _ => return None,
        })
    }

    /// The ladder in force.
    pub fn ladder(&self, dark: bool) -> Ladder {
        match dark {
            true => self.dark,
            false => self.light,
        }
    }

    /// 朱, in the mood in force.
    pub fn mark(&self, dark: bool) -> (u8, u8, u8) {
        match dark {
            true => self.mark_dark,
            false => self.mark_light,
        }
    }

    /// 金, in the mood in force.
    pub fn gold(&self, dark: bool) -> (u8, u8, u8) {
        match dark {
            true => self.gold_dark,
            false => self.gold_light,
        }
    }

    /// 紫（一至三品）, in the mood in force.
    pub fn purple(&self, dark: bool) -> (u8, u8, u8) {
        match dark {
            true => self.purple_dark,
            false => self.purple_light,
        }
    }

    /// 綠（六至七品）, in the mood in force.
    pub fn green(&self, dark: bool) -> (u8, u8, u8) {
        match dark {
            true => self.green_dark,
            false => self.green_light,
        }
    }

    /// 藍（八至九品）, in the mood in force.
    pub fn azure(&self, dark: bool) -> (u8, u8, u8) {
        match dark {
            true => self.azure_dark,
            false => self.azure_light,
        }
    }

    /// 黃（皇室）, in the mood in force.
    pub fn amber(&self, dark: bool) -> (u8, u8, u8) {
        match dark {
            true => self.amber_dark,
            false => self.amber_light,
        }
    }

    /// 橙 — 朱's second tone, in the mood in force.
    pub fn orange(&self, dark: bool) -> (u8, u8, u8) {
        if dark {
            self.orange_dark
        } else {
            self.orange_light
        }
    }

    /// 粉 — 紫's second tone, in the mood in force.
    pub fn pink(&self, dark: bool) -> (u8, u8, u8) {
        if dark {
            self.pink_dark
        } else {
            self.pink_light
        }
    }

    /// 青 — 藍's second tone, in the mood in force.
    pub fn cyan(&self, dark: bool) -> (u8, u8, u8) {
        if dark {
            self.cyan_dark
        } else {
            self.cyan_light
        }
    }

    /// 黃綠 — 綠's second tone, in the mood in force.
    pub fn lime(&self, dark: bool) -> (u8, u8, u8) {
        if dark {
            self.lime_dark
        } else {
            self.lime_light
        }
    }

    /// A theme by name, or `None` if nothing is called that.
    ///
    /// **Ten.** 【墨香】 says rank with warmth and 【黑白】 says it with nothing
    /// but weight — the second is not a lesser version of the first, it is what
    /// the design looks like with every colour taken away, which is also what a
    /// monochrome terminal and a colour-blind reader are left with.
    ///
    /// One more carries one of 宇浩's own candidate palettes onto a page of
    /// prose: 莫蘭迪. It is two anchors per mood plus 金 and 朱,
    /// and every other shade on the page is a rung worked out from them — so
    /// a theme is eight colours and no more.
    ///
    /// Seven are **borrowed**: `one-dark`, `github`, `monokai`,
    /// `dracula`, `tokyo-night`, `catppuccin` and `gruvbox` take their ink and
    /// paper from the theme they copy, and its code and Markdown colours
    /// exactly ([`Pinned`]); `github`, `tokyo-night`, `catppuccin` and
    /// `gruvbox` have both moods, the other three are dark only. The set is
    /// kept at ten.
    /// **A theme's name is ASCII**, because a command line is: `:theme ink`
    /// has to be typeable with the IME off, which is where a reader who has
    /// just opened the editor is, and the pinyin is an alias for the hand that
    /// thinks in the Chinese one.
    ///
    /// **The Chinese name is accepted here too**, because this is a file and
    /// not the command line: the IME is kept out of `:` on purpose, so 墨香
    /// cannot be typed *there* and `ink` is the name the menu offers — but
    /// `[theme] name = "黑白"` is written in an editor, by a writer who has an
    /// IME, and the manual has always said it works. It fell through to the
    /// branch that keeps the default colours under the new *label*, so the page
    /// stayed 墨香 and called itself 黑白.
    pub fn named(name: &str) -> Option<ThemeConfig> {
        match name.trim().to_ascii_lowercase().as_str() {
            // 墨香 — warm ink on a deep ground.
            "ink" | "moxiang" | "墨香" => Some(ThemeConfig::default()),
            // 黑白 — the same design with every colour taken away.
            "bw" | "heibai" | "mono" | "黑白" => Some(ThemeConfig {
                name: "bw".to_string(),
                // A true neutral, and no accident of temperature anywhere: the
                // ink is off-white so it does not glare, the ground is off-
                // black so it is not a hole in the screen.
                dark: Ladder {
                    ink: (0xE6, 0xE6, 0xE6),
                    paper: (0x1E, 0x1E, 0x1E),
                },
                light: Ladder {
                    ink: (0x1E, 0x1E, 0x1E),
                    paper: (0xF6, 0xF6, 0xF6),
                },
                // 金 and 朱 have to go on saying what they said — 「不是正文」
                // and 「這裏不對」 — with no hue to say it in, so they say it
                // by *position*: 金 is brighter than the writing (nothing else
                // on the page is), 朱 is brighter still and is the only thing
                // that ever reaches the ends of the ladder.
                gold_dark: (0xFF, 0xFF, 0xFF),
                gold_light: (0x00, 0x00, 0x00),
                mark_dark: (0xB4, 0xB4, 0xB4),
                mark_light: (0x6E, 0x6E, 0x6E),
                // Warning: **官服品色 has no hue to spend here** (#471). The other
                // nine themes inherit the three from the default, and 黑白
                // inherited them too — so the one theme whose whole question is
                // 「把顏色全拿走以後，這套設計還立不立得住」 shipped a purple
                // code span, a green quote and a blue link. They say the same
                // thing the way 金 and 朱 do in this theme: **by position**.
                // Three rungs, spread so the three are told apart from each
                // other and from the writing, and nothing is a colour.
                purple_dark: (0xCF, 0xCF, 0xCF),
                purple_light: (0x3C, 0x3C, 0x3C),
                green_dark: (0xB9, 0xB9, 0xB9),
                green_light: (0x55, 0x55, 0x55),
                azure_dark: (0xA3, 0xA3, 0xA3),
                azure_light: (0x6E, 0x6E, 0x6E),
                amber_dark: (0xDA, 0xDA, 0xDA),
                amber_light: (0x2A, 0x2A, 0x2A),
                // The second tones have even less room than the ranks: a new
                // grey where one is left, and the rank's own where none is.
                orange_dark: (0xC4, 0xC4, 0xC4),
                orange_light: (0x48, 0x48, 0x48),
                pink_dark: (0xCF, 0xCF, 0xCF),
                pink_light: (0x3C, 0x3C, 0x3C),
                cyan_dark: (0xA3, 0xA3, 0xA3),
                cyan_light: (0x6E, 0x6E, 0x6E),
                lime_dark: (0xB9, 0xB9, 0xB9),
                lime_light: (0x55, 0x55, 0x55),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // One Dark — Atom's palette as One Dark Pro paints it.
            // The page's ink and paper are One Dark's own text and ground, and
            // the rest of the ladder is this editor's; the code and the Markdown
            // take One Dark Pro's colours exactly (`ONE_DARK_PRO`). Dark only:
            // One Dark has no light half, and an invented one would not be it.
            //
            // Source: One Dark Pro, `themes/OneDark-Pro.json` (MIT, © Binaryify),
            // after Atom's `one-dark-syntax` (MIT, © GitHub). The two notices are
            // in `licenses/`.
            "one-dark" | "onedark" | "one_dark" => Some(ThemeConfig {
                name: "one-dark".to_string(),
                dark: Ladder {
                    ink: (0xAB, 0xB2, 0xBF),
                    paper: (0x28, 0x2C, 0x34),
                },
                light: Ladder {
                    ink: (0xAB, 0xB2, 0xBF),
                    paper: (0x28, 0x2C, 0x34),
                },
                dark_only: true,
                pinned: Some(ONE_DARK_PRO),
                // The accents everything else on the page uses — a heading in a
                // panel, a callout, the grid's own column — from the same seven
                // hues. 朱 is One Dark Pro's `editorError`, not its red, so an
                // error is never the colour of a heading.
                gold_dark: (0xE5, 0xC0, 0x7B),
                mark_dark: (0xC2, 0x40, 0x38),
                purple_dark: (0xC6, 0x78, 0xDD),
                green_dark: (0x98, 0xC3, 0x79),
                azure_dark: (0x61, 0xAF, 0xEF),
                amber_dark: (0xD1, 0x9A, 0x66),
                orange_dark: (0xD1, 0x9A, 0x66),
                pink_dark: (0xE0, 0x6C, 0x75),
                cyan_dark: (0x56, 0xB6, 0xC2),
                lime_dark: (0x98, 0xC3, 0x79),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // Dracula — the purple-toned dark theme, built as
            // `one-dark` is: its text and ground for the ink and paper, `DRACULA`
            // for the code and the Markdown, its own hues for the accents, its
            // `errorForeground` for 朱.
            //
            // Source: theme-dracula 2.25.1 (MIT, © Dracula Theme). Notice in
            // `licenses/`.
            "dracula" => Some(ThemeConfig {
                name: "dracula".to_string(),
                dark: Ladder {
                    ink: (0xF8, 0xF8, 0xF2),
                    paper: (0x28, 0x2A, 0x36),
                },
                light: Ladder {
                    ink: (0xF8, 0xF8, 0xF2),
                    paper: (0x28, 0x2A, 0x36),
                },
                dark_only: true,
                pinned: Some(DRACULA),
                gold_dark: (0xF1, 0xFA, 0x8C),
                mark_dark: (0xFF, 0x55, 0x55),
                purple_dark: (0xBD, 0x93, 0xF9),
                green_dark: (0x50, 0xFA, 0x7B),
                azure_dark: (0x8B, 0xE9, 0xFD),
                amber_dark: (0xFF, 0xB8, 0x6C),
                orange_dark: (0xFF, 0xB8, 0x6C),
                pink_dark: (0xFF, 0x79, 0xC6),
                cyan_dark: (0x8B, 0xE9, 0xFD),
                lime_dark: (0x50, 0xFA, 0x7B),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // Tokyo Night — Night and Light, built
            // as `github` is: each mood's text and ground for the ink and paper,
            // `TOKYO_NIGHT` and `TOKYO_NIGHT_LIGHT` for the code and the
            // Markdown, its terminal colours for the accents. Its
            // `errorForeground` is a grey (it is for the UI's error text), so 朱
            // is `editorError.foreground`.
            //
            // The light half needs the contrast-spaced ladder: on the sRGB
            // ladder its grey paper (#E6E7ED) under #343B59 text would leave a
            // selection in a table's cursor row 1.23:1 from the row. Spaced by
            // contrast it has 1.28.
            //
            // Source: enkia.tokyo-night 1.1.2 (MIT, © Enkia). Notice in
            // `licenses/`.
            "tokyo-night" | "tokyonight" | "tokyo_night" => Some(ThemeConfig {
                name: "tokyo-night".to_string(),
                dark: Ladder {
                    ink: (0xA9, 0xB1, 0xD6),
                    paper: (0x1A, 0x1B, 0x26),
                },
                light: Ladder {
                    ink: (0x34, 0x3B, 0x59),
                    paper: (0xE6, 0xE7, 0xED),
                },
                pinned: Some(TOKYO_NIGHT),
                pinned_light: Some(TOKYO_NIGHT_LIGHT),
                gold_dark: (0xE0, 0xAF, 0x68),
                gold_light: (0x8F, 0x5E, 0x15),
                mark_dark: (0xDB, 0x4B, 0x4B),
                mark_light: (0xBD, 0x40, 0x40),
                purple_dark: (0xBB, 0x9A, 0xF7),
                purple_light: (0x65, 0x35, 0x9D),
                green_dark: (0x9E, 0xCE, 0x6A),
                green_light: (0x38, 0x5F, 0x0D),
                azure_dark: (0x7A, 0xA2, 0xF7),
                azure_light: (0x29, 0x59, 0xAA),
                amber_dark: (0xFF, 0x9E, 0x64),
                amber_light: (0x96, 0x50, 0x27),
                orange_dark: (0xFF, 0x9E, 0x64),
                orange_light: (0x96, 0x50, 0x27),
                pink_dark: (0xF7, 0x76, 0x8E),
                pink_light: (0x8C, 0x43, 0x51),
                cyan_dark: (0x7D, 0xCF, 0xFF),
                cyan_light: (0x00, 0x6C, 0x86),
                lime_dark: (0x73, 0xDA, 0xCA),
                lime_light: (0x33, 0x63, 0x5C),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // Catppuccin — Mocha and Latte, built
            // as `github` is: each flavour's text and base for the ink and
            // paper, `CATPPUCCIN_MOCHA` and `CATPPUCCIN_LATTE` for the code and
            // the Markdown, its named colours for the accents (yellow for 金,
            // red for 朱, which is also its `errorForeground`).
            //
            // Latte's text is 7.1:1 on its base; it passes the floor between
            // grounds only because light ladders are spaced by contrast.
            //
            // Source: Catppuccin.catppuccin-vsc 3.19.0 (MIT, © Catppuccin).
            // Notice in `licenses/`.
            "catppuccin" => Some(ThemeConfig {
                name: "catppuccin".to_string(),
                dark: Ladder {
                    ink: (0xCD, 0xD6, 0xF4),
                    paper: (0x1E, 0x1E, 0x2E),
                },
                light: Ladder {
                    ink: (0x4C, 0x4F, 0x69),
                    paper: (0xEF, 0xF1, 0xF5),
                },
                pinned: Some(CATPPUCCIN_MOCHA),
                pinned_light: Some(CATPPUCCIN_LATTE),
                gold_dark: (0xF9, 0xE2, 0xAF),
                gold_light: (0xDF, 0x8E, 0x1D),
                mark_dark: (0xF3, 0x8B, 0xA8),
                mark_light: (0xD2, 0x0F, 0x39),
                purple_dark: (0xCB, 0xA6, 0xF7),
                purple_light: (0x88, 0x39, 0xEF),
                green_dark: (0xA6, 0xE3, 0xA1),
                green_light: (0x40, 0xA0, 0x2B),
                azure_dark: (0x89, 0xB4, 0xFA),
                azure_light: (0x1E, 0x66, 0xF5),
                amber_dark: (0xFA, 0xB3, 0x87),
                amber_light: (0xFE, 0x64, 0x0B),
                orange_dark: (0xFA, 0xB3, 0x87),
                orange_light: (0xFE, 0x64, 0x0B),
                pink_dark: (0xF5, 0xC2, 0xE7),
                pink_light: (0xEA, 0x76, 0xCB),
                cyan_dark: (0x89, 0xDC, 0xEB),
                cyan_light: (0x04, 0xA5, 0xE5),
                lime_dark: (0x94, 0xE2, 0xD5),
                lime_light: (0x17, 0x92, 0x99),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // Gruvbox — Dark and Light, Medium,
            // built as `github` is: each mood's text and ground for the ink and
            // paper, `GRUVBOX_DARK` and `GRUVBOX_LIGHT` for the code and the
            // Markdown, its palette for the accents. 朱 is its `errorForeground`,
            // the bright red in the dark and the deep one in the light.
            //
            // Source: jdinhlife.gruvbox 1.29.1 (MIT, © 2017 JD). Notice in
            // `licenses/`.
            "gruvbox" => Some(ThemeConfig {
                name: "gruvbox".to_string(),
                dark: Ladder {
                    ink: (0xEB, 0xDB, 0xB2),
                    paper: (0x28, 0x28, 0x28),
                },
                light: Ladder {
                    ink: (0x3C, 0x38, 0x36),
                    paper: (0xFB, 0xF1, 0xC7),
                },
                pinned: Some(GRUVBOX_DARK),
                pinned_light: Some(GRUVBOX_LIGHT),
                gold_dark: (0xFA, 0xBD, 0x2F),
                gold_light: (0xB5, 0x76, 0x14),
                mark_dark: (0xFB, 0x49, 0x34),
                mark_light: (0x9D, 0x00, 0x06),
                purple_dark: (0xD3, 0x86, 0x9B),
                purple_light: (0x8F, 0x3F, 0x71),
                green_dark: (0xB8, 0xBB, 0x26),
                green_light: (0x79, 0x74, 0x0E),
                azure_dark: (0x83, 0xA5, 0x98),
                azure_light: (0x07, 0x66, 0x78),
                amber_dark: (0xFE, 0x80, 0x19),
                amber_light: (0xAF, 0x3A, 0x03),
                orange_dark: (0xFE, 0x80, 0x19),
                orange_light: (0xAF, 0x3A, 0x03),
                pink_dark: (0xD3, 0x86, 0x9B),
                pink_light: (0x8F, 0x3F, 0x71),
                cyan_dark: (0x8E, 0xC0, 0x7C),
                cyan_light: (0x42, 0x7B, 0x58),
                lime_dark: (0xB8, 0xBB, 0x26),
                lime_light: (0x79, 0x74, 0x0E),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // 莫蘭迪 — the greyest grounds of the ten and muted accents, 朱 brought down to a
            // dusty brick red. Not the lowest text contrast (9.2:1 dark, 12.2:1
            // light): one-dark and Catppuccin Latte sit lower.
            "morandi" | "molandi" | "莫蘭迪" | "莫兰迪" => Some(ThemeConfig {
                name: "morandi".to_string(),
                dark: Ladder {
                    ink: (0xC8, 0xC1, 0xB6),
                    paper: (0x20, 0x1F, 0x1D),
                },
                light: Ladder {
                    ink: (0x2C, 0x28, 0x24),
                    paper: (0xED, 0xEA, 0xE4),
                },
                gold_dark: (0xC7, 0xA7, 0x8C),
                gold_light: (0x82, 0x64, 0x49),
                mark_dark: (0xB9, 0x7B, 0x71),
                mark_light: (0x97, 0x4F, 0x44),
                // 橙 leans toward 朱 here: this theme's 金 is a tan, and 52° sat
                // nine degrees from it.
                orange_dark: (0xE2, 0x9D, 0x83),
                orange_light: (0x94, 0x56, 0x3D),
                pink_dark: (0xD1, 0xA0, 0xB6),
                pink_light: (0x90, 0x52, 0x70),
                cyan_dark: (0x83, 0xB6, 0xB9),
                cyan_light: (0x42, 0x6D, 0x71),
                lime_dark: (0xA2, 0xB3, 0x86),
                lime_light: (0x59, 0x6C, 0x42),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // Monokai — VS Code's, after Wimer Hazenberg's. Built as
            // `one-dark` is: its text and ground for the ink and paper, `MONOKAI`
            // for the code and the Markdown, its own hues for the accents, and
            // VS Code's default error red for 朱, since the theme sets none.
            //
            // Source: VS Code, `extensions/theme-monokai` (MIT, © Microsoft),
            // from Colorsublime's themes (MIT). Notices in `licenses/`.
            "monokai" => Some(ThemeConfig {
                name: "monokai".to_string(),
                dark: Ladder {
                    ink: (0xF8, 0xF8, 0xF2),
                    paper: (0x27, 0x28, 0x22),
                },
                light: Ladder {
                    ink: (0xF8, 0xF8, 0xF2),
                    paper: (0x27, 0x28, 0x22),
                },
                dark_only: true,
                pinned: Some(MONOKAI),
                gold_dark: (0xE6, 0xDB, 0x74),
                mark_dark: (0xF1, 0x4C, 0x4C),
                purple_dark: (0xAE, 0x81, 0xFF),
                green_dark: (0xA6, 0xE2, 0x2E),
                azure_dark: (0x66, 0xD9, 0xEF),
                amber_dark: (0xFD, 0x97, 0x1F),
                orange_dark: (0xFD, 0x97, 0x1F),
                pink_dark: (0xF9, 0x26, 0x72),
                cyan_dark: (0x66, 0xD9, 0xEF),
                lime_dark: (0xA6, 0xE2, 0x2E),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            // GitHub — Dark Default and Light Default, the most installed theme in
            // VS Code. A borrowed theme with **both** moods, so it carries a
            // pinned table for each. 朱 is GitHub's
            // `errorForeground`; in the light mood that is its keyword red too,
            // which is GitHub's choice and kept.
            //
            // Source: github-vscode-theme 6.3.5 (MIT, © Primer). Notice in
            // `licenses/`.
            "github" | "github-theme" => Some(ThemeConfig {
                name: "github".to_string(),
                dark: Ladder {
                    ink: (0xE6, 0xED, 0xF3),
                    paper: (0x0D, 0x11, 0x17),
                },
                light: Ladder {
                    ink: (0x1F, 0x23, 0x28),
                    paper: (0xFF, 0xFF, 0xFF),
                },
                pinned: Some(GITHUB_DARK),
                pinned_light: Some(GITHUB_LIGHT),
                gold_dark: (0xD2, 0x99, 0x22),
                gold_light: (0x9A, 0x67, 0x00),
                mark_dark: (0xF8, 0x51, 0x49),
                mark_light: (0xCF, 0x22, 0x2E),
                purple_dark: (0xD2, 0xA8, 0xFF),
                purple_light: (0x82, 0x50, 0xDF),
                green_dark: (0x7E, 0xE7, 0x87),
                green_light: (0x11, 0x63, 0x29),
                azure_dark: (0x79, 0xC0, 0xFF),
                azure_light: (0x05, 0x50, 0xAE),
                amber_dark: (0xFF, 0xA6, 0x57),
                amber_light: (0x95, 0x38, 0x00),
                orange_dark: (0xFF, 0xA6, 0x57),
                orange_light: (0x95, 0x38, 0x00),
                pink_dark: (0xFF, 0x7B, 0x72),
                pink_light: (0xCF, 0x22, 0x2E),
                cyan_dark: (0xA5, 0xD6, 0xFF),
                cyan_light: (0x0A, 0x30, 0x69),
                lime_dark: (0x7E, 0xE7, 0x87),
                lime_light: (0x11, 0x63, 0x29),
                prose_dark: None,
                prose_light: None,
                ..ThemeConfig::default()
            }),
            _ => None,
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        ThemeConfig {
            name: "ink".to_string(),
            mode: Mode::Auto,
            ground: Ground::Paint,
            status_bar: StatusBar::Sunken,
            // **The page is cool and the writing is near-white.** 墨香's own
            // pair — a bone ink on a warm near-black — is the right skin for a
            // *panel*, where it belongs; laid over the whole page it
            // makes every grey on the ladder a warm grey, and then the prose,
            // the headings and the furniture are all the same colour and the
            // page has no ranks in it. So the page keeps the ink 白 and the
            // ground 墨, and the warmth goes to 金, below, which is worth
            // finding precisely because most of the screen is not warm.
            dark: Ladder {
                // **Dimmer than white bone, on purpose.** #E8E4DA against this
                // ground is 13.7:1, and past about 12:1 a light face on a dark
                // page starts to bloom: too bright, glaring, haloed. 10:1 is the
                // comfortable end of the band for hours of prose.
                //
                // Warning: **11:1, not 10:1** — every rung below is a fraction of
                // this one, so dimming the ink dims the whole page with it.
                // At 10:1 a mark on 第 27 檔 falls to 5.5:1 against the paper
                // and stops reading as a mark at all; 11:1 puts it back over 6.
                // The ink is the ceiling the ladder hangs from.
                ink: (0xD2, 0xCE, 0xC4),
                // 松烟**黑**, not 松烟綠. G above R above B at this darkness
                // reads as a muddy green rather than as ink, and the whole
                // ladder would inherit it, because every rung is a step from 墨
                // to 紙. Neutral, a
                // shade cool: the warmth on this page is the ink's and 金's,
                // and it is worth finding precisely because the ground is not
                // warm.
                paper: (0x18, 0x1A, 0x1D),
            },
            // 墨 on paper is darker than 墨 on a screen, which gives the light
            // mood the range its top rungs need to stay readable.
            //
            // Warning: **The ink takes the paper's hue.** An ink with G above R
            // above B (#262A27, OKLCH hue 153°, a green) sends every grey
            // between it and the cream paper (hue 92°) through olive on the
            // way: line numbers and markers at 107°, the same muddy cast the
            // dark paper avoids. #2A2923 sits at the paper's hue with the same
            // 12.2:1, so the ladder is one hue from end to end.
            light: Ladder {
                ink: (0x2A, 0x29, 0x23),
                paper: (0xF1, 0xEB, 0xD9),
            },
            // A seal's red on paper; lighter in the dark, for the same reason
            // the ink is dimmer there.
            //
            // Warning: **朱 is 朱, not orange.** A washed terracotta such as
            // #D2785A (OKLCH hue 39°) reads as orange the moment a real orange
            // stands beside it. Both moods sit at 29–30°, the hue of sRGB's own
            // red, and 橙 has a slot of its own.
            mark_light: (0xB3, 0x24, 0x1B),
            mark_dark: (0xEC, 0x5D, 0x4B),
            // 墨香's own bone, kept for the one job it is best at. On a light
            // page a bone would be invisible, so there it is the same warmth
            // taken the other way down: a dark gold on cream.
            gold_dark: (0xD8, 0xC9, 0x9A),
            gold_light: (0x6B, 0x54, 0x26),
            // 一至三品. Light-mode values are 宇浩's own site's, which is where
            // the reader already reads 代碼 in this colour.
            purple_dark: (0xC8, 0xAB, 0xFA),
            purple_light: (0x6F, 0x42, 0xC1),
            // 六至七品. Softened from the site's mint (#3DD68C): a neon green
            // on a warm near-black is a terminal's colour, not a manuscript's.
            green_dark: (0x8F, 0xC9, 0xA0),
            green_light: (0x18, 0x79, 0x4E),
            // 八至九品 — **青, not 靛.** The site's #A8B1FF sits at hue 234°,
            // twenty-eight degrees from the 紫 above it, and reads as another
            // purple; 「官袍的藍不是紫色」. 201° is sixty degrees clear of it.
            azure_dark: (0x6F, 0xB4, 0xD9),
            azure_light: (0x1F, 0x5C, 0x8A),
            amber_dark: (0xC9, 0x93, 0x2E),
            amber_light: (0x8A, 0x5F, 0x12),
            // The four second tones, worked out in OKLCH against this ground:
            // 橙 52°, 粉 350°, 青 200°, 黃綠 125°, each held under the prose
            // (7.8–9.3:1 dark, 4.7–5.0:1 light) like the ranks they belong to.
            orange_dark: (0xF2, 0x98, 0x5F),
            orange_light: (0xA4, 0x52, 0x0F),
            pink_dark: (0xED, 0x9A, 0xC1),
            pink_light: (0xA5, 0x3C, 0x75),
            cyan_dark: (0x67, 0xC6, 0xCB),
            cyan_light: (0x15, 0x70, 0x79),
            lime_dark: (0xAA, 0xC7, 0x77),
            lime_light: (0x51, 0x6F, 0x21),
            fill: false,
            inactive: 100,
            focus: 50,
            dark_only: false,
            pinned: None,
            pinned_light: None,
            prose_dark: Some(INK_PROSE_DARK),
            prose_light: Some(INK_PROSE_LIGHT),
        }
    }
}

/// Which markup a file is written in, by extension or by name.
///
/// The reliable answer for a manuscript whose files do not say: a novel written
/// in Typst with its chapters filed as `.txt` is one line here, and then every
/// chapter is read right — including the ones that are nothing but writing and
/// have no Typst in them to find.
///
/// ```toml
/// [syntax]
/// txt = "typst"                 # every .txt in this project
/// "筆記.txt" = "markdown"        # …except this one
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyntaxConfig {
    /// Extension (without the dot) or exact file name → language.
    pub by_name: HashMap<String, String>,
}

impl SyntaxConfig {
    /// What this config says about `name`, if anything.
    ///
    /// The exact name wins over the extension: a project can say "all my `.txt`
    /// are Typst, except that one".
    pub fn of(&self, name: &str) -> Option<&str> {
        if let Some(said) = self.by_name.get(name) {
            return Some(said);
        }
        let extension = name.rsplit_once('.')?.1;
        self.by_name.get(extension).map(String::as_str)
    }
}

/// One keymap's own lines, by mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeymapKeys {
    pub normal: HashMap<String, Vec<String>>,
    pub select: HashMap<String, Vec<String>>,
    pub insert: HashMap<String, Vec<String>>,
    /// Its own groups' names (`label`), under this keymap only.
    pub labels: HashMap<String, String>,
    /// How its tables were written (its groups, their order).
    pub shapes: yumete_cjk::KeyShapes,
}

/// Keymap overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyConfig {
    /// Normal-mode aliases: pressing the key on the left behaves as pressing
    /// **the keys** on the right.
    ///
    /// A sequence rather than a single key: not everything this editor can do
    /// is one keypress. Joining a line onto the one above is `k` then `J`, so
    /// `"z" = "kJ"` puts it on one key with one config line.
    ///
    /// Warning: **The example is spelled out of keys both vim and helix have.**
    /// `J` and `gJ` carry helix's own meanings, and a key in neither (an
    /// upward join of its own) would not mean the same to either reader.
    ///
    /// **The left may be a sequence too** (#428): `"dd" = "xd"`.
    ///
    /// **The right is a list** (helix's shape): one command, or
    /// several run in order (`["select_all", ":write"]`). A group's keys,
    /// written as helix writes them (`[keys.normal.space]` then `q = …`), are
    /// here as runs (`"<space>q"`).
    pub normal: HashMap<String, Vec<String>>,
    /// Select mode's own lines (`[keys.select]`), laid over `normal`'s: select
    /// mode takes every Normal-mode line too (helix does not, and its users
    /// have asked for it since 2022, helix #2125).
    pub select: HashMap<String, Vec<String>>,
    /// Insert mode's lines (`[keys.insert]`).
    pub insert: HashMap<String, Vec<String>>,
    /// **A table grid's own lines** (`[keys.table]`), laid over
    /// `normal`'s as `select` is: a table's grid takes every Normal-mode
    /// line too.
    pub table: HashMap<String, Vec<String>>,
    /// **A prompt's, a picker's and a sidebar's lines** (`[keys.prompt]`,
    /// `[keys.picker]`, `[keys.sidebar]`): one key a line, its
    /// commands from that place's own list (`yumete_cjk::actions::Place`).
    pub prompt: HashMap<String, Vec<String>>,
    pub picker: HashMap<String, Vec<String>>,
    /// A picker's list while it has the keys (`[keys.picker_list]`,
    /// `[editor] picker_browse`), read before `[keys.picker]`.
    pub picker_list: HashMap<String, Vec<String>>,
    pub sidebar: HashMap<String, Vec<String>>,
    /// A panel box's lines (`[keys.field]`), read before `[keys.prompt]`.
    pub field: HashMap<String, Vec<String>>,
    /// A preview window's lines (`[keys.preview]`): the page's scroll keys
    /// and the commands that make sense where there is no text.
    pub preview: HashMap<String, Vec<String>>,
    /// **The names of a reader's own groups**, by the keys that open them
    /// (`label = "My tools"` in `[keys.normal.space.x]` → `"<space>x"`):
    /// the title of that group's menu. helix cannot name one.
    pub labels: HashMap<String, String>,
    /// **How the tables were written**: which keys are groups
    /// (a table under a key takes the key), the file's order, and a command
    /// row's own menu text. `normal`, `select` and `table` are their runs.
    pub shapes: yumete_cjk::KeyShapes,
    /// **Lines for one keymap only** (`[keys.helix.normal]`, `[keys.vim.insert]`
    /// and the like), laid after the shared tables while that
    /// keymap is in force. The shared tables hold under both.
    pub helix: KeymapKeys,
    pub vim: KeymapKeys,
    /// A whole table of such lines, shipped: `[keys] preset = "vim"`.
    pub preset: KeyPreset,
    /// **The yumete flavour** — what yumete adds over whichever preset is in
    /// use (`[keys] flavor = "off" | "basic" | "full"`, factory `basic`, and
    /// `[keys.flavor_items]` for one item apart from the level).
    /// The items are listed in `yumete_cjk::FlavorItem`.
    ///
    /// Warning: **`[keys.normal]` still wins.** The alias layer rewrites a key
    /// before anything here is read, which is why the command's report says so
    /// of every item it lists.
    pub flavor: Flavor,
    /// **The reader's own keys follow them into the places** (`[keys]
    /// inherit`, on at the factory): a `[keys.normal]` line of
    /// one key naming one command a sidebar or a preview has works there, and a
    /// `[keys.insert]` one in a prompt and a picker. The place's own table
    /// wins, and the defaults never come over (Emacs's remap by command).
    pub inherit: bool,
}

impl Default for KeyConfig {
    fn default() -> Self {
        KeyConfig {
            normal: HashMap::new(),
            select: HashMap::new(),
            insert: HashMap::new(),
            table: HashMap::new(),
            prompt: HashMap::new(),
            picker: HashMap::new(),
            picker_list: HashMap::new(),
            sidebar: HashMap::new(),
            field: HashMap::new(),
            preview: HashMap::new(),
            labels: HashMap::new(),
            shapes: yumete_cjk::KeyShapes::default(),
            helix: KeymapKeys::default(),
            vim: KeymapKeys::default(),
            preset: KeyPreset::default(),
            flavor: Flavor::default(),
            inherit: true,
        }
    }
}

/// **What a language can be told to run** (Feature #197).
///
/// `tinymist preview` was written into the front end in Rust, which is the
/// wrong place for it: whether a `.typ` is previewed by tinymist and a `.md` is
/// formatted by rumdl is a fact about the reader's machine, not about the
/// editor. So it is config:
///
/// ```toml
/// [language.typst]
/// preview = { run = "tinymist preview --no-open {file}", kind = "server" }
/// format  = { run = "typstfmt {file}" }
///
/// [language.markdown]
/// format = { run = "rumdl check --fix {file}" }
/// ```
///
/// **The verbs are language-independent** — `:preview`, `:format` — so one key
/// means one thing in every file and the config says how it is done here.
///
/// **A project may define these**, and the safety is in *how* they run: no
/// shell (so `;` and `$( )` are ordinary characters, not syntax), placeholders
/// substituted as **whole arguments** (so a file named `我的 稿;rm -rf ~.md`
/// cannot become a second command), and the line is checked when the config is
/// read — an unbalanced quote, an unknown `{placeholder}` or a shell
/// metacharacter is a config error that names the file, rather than a command
/// that quietly does something else.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Runner {
    /// The command line, as written.
    pub run: String,
    /// Whether it finishes (`once`), or runs until it is stopped (`server`),
    /// or takes the buffer on stdin and gives it back (`filter`).
    pub kind: RunKind,
}

/// How a language's command is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunKind {
    /// Runs, says what it said, and is done.
    #[default]
    Once,
    /// Runs until it is stopped, and its output is watched for an address.
    Server,
    /// Takes the buffer on stdin and replaces it with what comes back.
    Filter,
}

impl RunKind {
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["once", "server", "filter"];

    fn parse(word: &str) -> Option<RunKind> {
        match word.trim() {
            "once" | "" => Some(RunKind::Once),
            "server" => Some(RunKind::Server),
            "filter" => Some(RunKind::Filter),
            _ => None,
        }
    }
}

impl Runner {
    /// The program and its arguments, with the placeholders filled in.
    ///
    /// **Never a shell.** The line is split on whitespace outside quotes, and
    /// each placeholder becomes one whole argument — so nothing in a file name
    /// can start a second command.
    pub fn argv(&self, file: &str) -> Option<Vec<String>> {
        let mut out = Vec::new();
        let mut word = String::new();
        let mut quote: Option<char> = None;
        let mut any = false;
        for c in self.run.chars() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), c) => word.push(c),
                (None, '"') | (None, '\'') => quote = Some(c),
                (None, c) if c.is_whitespace() => {
                    if any {
                        out.push(std::mem::take(&mut word));
                        any = false;
                    }
                }
                (None, c) => word.push(c),
            }
            if !c.is_whitespace() || quote.is_some() {
                any = true;
            }
        }
        if quote.is_some() {
            return None;
        }
        if any {
            out.push(word);
        }
        // Whole arguments, one substitution each.
        let path = Path::new(file);
        let dir = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        // **One pass, not three.** Chained `replace`s substitute into what the
        // previous one just wrote: a manuscript called `{name}.md` would come
        // back as `{name}.md.md`, and the program would be handed a path that
        // is not the buffer's — which with `kind = "once"` means re-reading a file nobody
        // formatted.
        let fill = |word: &str| -> String {
            let mut out = String::with_capacity(word.len());
            let mut rest = word;
            while let Some(at) = rest.find('{') {
                out.push_str(&rest[..at]);
                let after = &rest[at..];
                let (name_of, len) = match after.find('}') {
                    Some(end) => (&after[1..end], end + 1),
                    None => break,
                };
                out.push_str(match name_of {
                    "file" => file,
                    "dir" => &dir,
                    "name" => &name,
                    // Checked at load; anything else is passed through as the
                    // text it is rather than guessed at.
                    _ => &after[..len],
                });
                rest = &after[len..];
            }
            out.push_str(rest);
            out
        };
        Some(out.iter().map(|w| fill(w)).collect())
    }

    /// What is wrong with this command line, if anything.
    ///
    /// Checked when the config is read, so a typo is a message about the config
    /// rather than a command that runs and does something else.
    pub fn fault(&self) -> Option<String> {
        if self.run.trim().is_empty() {
            return Some(said(
                "空的命令".to_string(),
                "空的命令".to_string(),
                "the command is empty".to_string(),
            ));
        }
        if let Some(c) = self.run.chars().find(|c| "|;&<>`$".contains(*c)) {
            return Some(said(
                format!("命令里有 '{c}'——这里不经过 shell，管道和重定向不会照你想的跑"),
                format!("命令裏有 '{c}'——這裏不經過 shell，管道和重定向不會照你想的跑"),
                format!("the command has '{c}': it does not run through a shell, so pipes and redirects do not work"),
            ));
        }
        let mut rest = self.run.as_str();
        while let Some(at) = rest.find('{') {
            let after = &rest[at + 1..];
            let Some(end) = after.find('}') else {
                return Some(said(
                    "{ 没有配对的 }".to_string(),
                    "{ 没有配對的 }".to_string(),
                    "a { with no }".to_string(),
                ));
            };
            let name = &after[..end];
            if !["file", "dir", "name"].contains(&name) {
                return Some(said(
                    format!("不认识的占位符 {{{name}}}——只有 {{file}} {{dir}} {{name}}"),
                    format!("不認識的佔位符 {{{name}}}——只有 {{file}} {{dir}} {{name}}"),
                    format!("unknown placeholder {{{name}}}; only {{file}} {{dir}} {{name}}"),
                ));
            }
            rest = &after[end + 1..];
        }
        if self.argv("x").is_none() {
            return Some(said(
                "引号没有配对".to_string(),
                "引號没有配對".to_string(),
                "a quote with no partner".to_string(),
            ));
        }
        None
    }
}

/// **Exactly one character** as the eye counts it — one grapheme, so a
/// letter with its accent or a flag is one — and one cell wide when
/// `narrow`.
fn one_character(text: &str, narrow: bool) -> bool {
    yumete_cjk::grapheme_count(text) == 1 && (!narrow || yumete_cjk::str_width(text) == 1)
}

/// **A complaint in the language the editor speaks**: Simplified, Traditional
/// and English, side by side so a complaint is written in one place. The
/// language is [`yumete_cjk::speaks_english`] and
/// [`yumete_cjk::speaks_simplified`], set by the front end before it loads.
///
/// The config crate sits below the messages table (`yumete-core` does not
/// depend on it, and it must not depend on the editor core), so its
/// complaints carry their own three forms rather than a tag.
pub(crate) fn said(zhs: String, zht: String, en: String) -> String {
    match (
        yumete_cjk::speaks_english(),
        yumete_cjk::speaks_simplified(),
    ) {
        (true, _) => en,
        (false, true) => zhs,
        (false, false) => zht,
    }
}

/// `[table] key = "word"` is not one of `names` — the list is generated from
/// the type's own `NAMES`, so a new value never has to be written out twice.
fn one_of(at: &str, word: &str, names: &[&str]) -> String {
    let zh = match names {
        [a, b] => format!("{a} 或 {b}"),
        _ => names.join("、"),
    };
    let en = match names {
        [a, b] => format!("{a} or {b}"),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
        [] => String::new(),
    };
    said(
        format!("{at} = \"{word}\" 只能是 {zh}"),
        format!("{at} = \"{word}\" 只能是 {zh}"),
        format!("{at} = \"{word}\": only {en}"),
    )
}

/// **`at = "word"` said when `parse` does not take the word written**, the
/// list of what it does take given as `names`. Nothing is said when the key
/// is not written.
fn check_word<T>(
    problems: &mut Vec<String>,
    at: &str,
    written: &Option<String>,
    parse: impl Fn(&str) -> Option<T>,
    names: &[&str],
) {
    if let Some(word) = written.as_deref() {
        if parse(word).is_none() {
            problems.push(one_of(at, word, names));
        }
    }
}

/// `low` to `high`, as a complaint says a range.
fn span(low: usize, high: usize) -> String {
    said(
        format!("{low} 到 {high}"),
        format!("{low} 到 {high}"),
        format!("{low} to {high}"),
    )
}

/// 0, or `low` to `high`: a range that 0 also turns off.
fn zero_or(low: usize, high: usize) -> String {
    said(
        format!("0，或者 {low} 到 {high}"),
        format!("0，或者 {low} 到 {high}"),
        format!("0, or {low} to {high}"),
    )
}

/// The ways `[ime] commit` is written.
const COMMIT_NAMES: &[&str] = &["default", "delayed", "unique", "fluency"];
/// `[editor] line_numbers`.
const LINE_NUMBER_NAMES: &[&str] = &["absolute", "relative", "none"];
/// `[editor] language`: the names, then every spelling each one is known by.
const LANGUAGES: &[(&str, &[&str])] = &[
    ("auto", &[]),
    (
        "zht",
        &[
            "zh", "tc", "zh-hant", "zh-tw", "chinese", "中文", "繁體", "繁体",
        ],
    ),
    ("zhs", &["sc", "zh-hans", "zh-cn", "简体", "簡體"]),
    ("en", &["english"]),
];
/// `[editor] tab_inserts`.
const TAB_INSERTS_NAMES: &[&str] = &["spaces", "tab"];
/// `[ime] system`.
const SYSTEM_IME_NAMES: &[&str] = &["auto", "keep"];

/// The words `[editor] whitespace` takes.
pub const WHITESPACE_WORDS: &[&str] = &["off", "boundary", "selection", "trailing", "all"];

/// The words `[editor] selection_highlight_case` takes.
pub const SELECTION_HIGHLIGHT_CASE_WORDS: &[&str] = &["respect", "ignore", "by_place"];

/// The words `[editor] end_of_line_diagnostics` writes.
pub const EOL_DIAGNOSTIC_WORDS: &[&str] = &["off", "basic", "full"];

/// **`[editor] end_of_line_diagnostics` as one of its three words**, helix's
/// five folded in so a config written for helix keeps its meaning:
/// `disable` is off, `error` and `warning` are basic (helix draws from the
/// level named up, and errors and warnings are what basic draws), `info`
/// and `hint` are full. `None` for anything else.
pub fn eol_diagnostics_word(word: &str) -> Option<&'static str> {
    match word.trim() {
        "off" | "disable" => Some("off"),
        "basic" | "error" | "warning" => Some("basic"),
        "full" | "info" | "hint" => Some("full"),
        _ => None,
    }
}

/// The fully-resolved configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub editor: EditorConfig,
    pub theme: ThemeConfig,
    pub panel: PanelConfig,
    pub ime: ImeConfig,
    pub syntax: SyntaxConfig,
    pub keys: KeyConfig,
    pub export: ExportConfig,
    pub ghost_text: GhostTextConfig,
    /// What each language can be told to run, by verb: `preview`, `format`, and
    /// whatever else a reader names. Some come filled in ([`factory_runners`]).
    pub language: HashMap<String, HashMap<String, Runner>>,
    /// **Which program answers for a language** (#53/#54) — 語言名 → 候選。
    ///
    /// `[lsp.rust] command = "rust-analyzer"` for one, or an array of tables
    /// for several, of which **the first one installed wins**:
    ///
    /// ```toml
    /// [[lsp.python]]
    /// command = "ty"
    /// args = ["server"]
    /// [[lsp.python]]
    /// command = "ruff"
    /// args = ["server"]
    /// ```
    ///
    /// Warning: **A list of names would not do** — each candidate has its own
    /// arguments (`ruff server`, `ty server`, but `jedi-language-server` takes
    /// none), which is why it is a list of *tables*. helix's `languages.toml`
    /// has the same shape for the same reason: it names five servers for
    /// python and defines each one's command separately.
    ///
    /// Some are filled in for you ([`factory_servers`]); naming a language
    /// here replaces its whole list, and `command = ""` turns it off.
    ///
    /// Warning: **`[lsp."*"]` is not here**: it is in [`Config::every_language`],
    /// so no language can be named `*` and nothing has to skip it.
    pub lsp: HashMap<String, Vec<Server>>,
    /// **`[lsp."*"]`: servers for every language**, started beside each
    /// language's own — a spelling or grammar checker (`harper-ls`,
    /// `typos-lsp`) has something to say in a comment of any language and in
    /// plain text. Nothing comes filled in. Read through [`Config::servers`].
    pub every_language: Vec<ForEvery>,
}

/// One server of `[lsp."*"]`, and the languages it stays out of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForEvery {
    pub server: Server,
    /// **Where it does not start**: `except = ["toml", "text"]`. A language's
    /// own `command = ""` turns off its own servers only, so this is how a
    /// checker is kept out of a language whose own server is still wanted.
    pub except: Vec<String>,
}

/// The key of `[lsp."*"]`.
pub const EVERY_LANGUAGE: &str = "*";

impl Config {
    /// **What runs for `language`**, in order: its own list, then the servers
    /// of `[lsp."*"]` that do not except it. A program on both lists starts
    /// once, as the language's own.
    ///
    /// Warning: **Its own list first**: the questions that go to one server
    /// (`first_for`) go to the language's own, not to a spelling checker.
    pub fn servers(&self, language: &str) -> Vec<&Server> {
        let own = self.lsp.get(language).into_iter().flatten();
        let every = self
            .every_language
            .iter()
            .filter(|one| !one.except.iter().any(|name| name == language))
            .map(|one| &one.server);
        let mut out: Vec<&Server> = Vec::new();
        for server in own.chain(every) {
            if !server.command.is_empty() && !out.iter().any(|s| s.command == server.command) {
                out.push(server);
            }
        }
        out
    }

    /// Whether `[lsp."*"]` adds a server to `language`.
    pub fn every_language_serves(&self, language: &str) -> bool {
        self.every_language.iter().any(|one| {
            !one.server.command.is_empty() && !one.except.iter().any(|name| name == language)
        })
    }
}

/// The program that answers for one language, and how it is started.
///
/// Warning: **No shell, and no placeholders.** A language server is started once and
/// told everything over its own pipe — nothing about a file name reaches the
/// command line — so the whole class of quoting questions [`Runner`] has to
/// answer does not arise here. `args` is a list because that is what it is;
/// splitting a string would put those questions back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Server {
    /// The program. **Empty means 「not this language」**, which is how a
    /// reader turns off one of the two that come filled in.
    pub command: String,
    pub args: Vec<String>,
    /// **helix's `config`**: any table, sent to the server as
    /// `initializationOptions` in `initialize`, pushed again in a
    /// `workspace/didChangeConfiguration` once it is ready, and read for the
    /// sections it asks about in `workspace/configuration` (as helix does all
    /// three). `None` when the entry has none.
    ///
    /// ```toml
    /// [lsp.json]
    /// command = "vscode-json-language-server"
    /// args = ["--stdio"]
    /// config = { provideFormatter = true, json = { validate = { enable = true } } }
    /// ```
    ///
    /// Warning: **Replaced with its entry, never merged.** Naming a language
    /// replaces its whole list, so an entry written without `config` has
    /// none, even where the factory entry for the same program had one.
    pub config: Option<serde_json::Value>,
}

/// The servers that come filled in: go and rust, mojo, python, helix's lists
/// for Markdown and Typst, and helix's list for every other language yumete
/// colours.
///
/// Warning: **Filled in is not started.** Nothing is spawned until a file of that
/// language is really opened, and if the program is not on the machine the
/// editor says so once and carries on — an editor that refused to open a
/// `.rs` because a tool is missing would be worse than one with no servers at
/// all.
pub fn factory_servers() -> HashMap<String, Vec<Server>> {
    let one = |command: &str, args: &[&str]| Server {
        command: command.to_string(),
        args: args.iter().map(|a| a.to_string()).collect(),
        config: None,
    };
    // **helix's `config`, where it changes what the server does here**
    // (helix's `languages.toml`). Warning: **The
    // vscode servers have no formatter without it**: they register one only
    // when `provideFormatter` is in their initialization options. helix's
    // tables for gopls, rust-analyzer, lua-language-server and
    // typescript-language-server are left out: they set inlay hints, which
    // yumete does not ask for, and typescript's names helix as the host.
    let with = |server: Server, config: serde_json::Value| Server {
        config: Some(config),
        ..server
    };
    HashMap::from([
        // rust-analyzer comes with rustup and gopls is Go's own: one obvious
        // answer each.
        ("rust".to_string(), vec![one("rust-analyzer", &[])]),
        // Warning: **Not helix's `golangci-lint-langserver`**: it needs its
        // `command` in initialization options, and without it golangci-lint 2
        // reports nothing. A server here can be given them (`config`), so it
        // could come with helix's `config`; not added yet.
        ("go".to_string(), vec![one("gopls", &[])]),
        // **Every language yumete colours takes helix's list** (helix's
        // `languages.toml`). Only what is installed starts, so a list costs
        // nothing to a machine without it; and 「jdtls is not installed」 says
        // what to do, where 「no server is configured」 would not. Python and Mojo below keep their own reasons.
        ("ada".to_string(), vec![one("ada_language_server", &[])]),
        (
            "bash".to_string(),
            vec![one("bash-language-server", &["start"])],
        ),
        ("c".to_string(), vec![one("clangd", &[])]),
        ("cpp".to_string(), vec![one("clangd", &[])]),
        (
            "css".to_string(),
            vec![with(
                one("vscode-css-language-server", &["--stdio"]),
                serde_json::json!({ "provideFormatter": true, "css": { "validate": { "enable": true } } }),
            )],
        ),
        ("gas".to_string(), vec![one("asm-lsp", &[])]),
        ("nasm".to_string(), vec![one("asm-lsp", &[])]),
        (
            "html".to_string(),
            vec![
                with(
                    one("vscode-html-language-server", &["--stdio"]),
                    serde_json::json!({ "provideFormatter": true }),
                ),
                one("superhtml", &["lsp"]),
            ],
        ),
        ("java".to_string(), vec![one("jdtls", &[])]),
        (
            "javascript".to_string(),
            vec![one("typescript-language-server", &["--stdio"])],
        ),
        (
            "typescript".to_string(),
            vec![one("typescript-language-server", &["--stdio"])],
        ),
        (
            "tsx".to_string(),
            vec![one("typescript-language-server", &["--stdio"])],
        ),
        (
            "json".to_string(),
            vec![with(
                one("vscode-json-language-server", &["--stdio"]),
                serde_json::json!({ "provideFormatter": true, "json": { "validate": { "enable": true } } }),
            )],
        ),
        ("lua".to_string(), vec![one("lua-language-server", &[])]),
        ("pascal".to_string(), vec![one("pasls", &[])]),
        (
            "r".to_string(),
            vec![one(
                "R",
                &["--vanilla", "--no-echo", "-e", "languageserver::run()"],
            )],
        ),
        // taplo's empty table is helix's too.
        (
            "toml".to_string(),
            vec![
                with(one("taplo", &["lsp", "stdio"]), serde_json::json!({})),
                one("tombi", &["lsp"]),
            ],
        ),
        (
            "yaml".to_string(),
            vec![
                one("yaml-language-server", &["--stdio"]),
                one("ansible-language-server", &["--stdio"]),
            ],
        ),
        ("zig".to_string(), vec![one("zls", &[])]),
        // **Mojo 的服務器跟着 Mojo 一起裝**：`mojo-lsp-server` 和 `mojo` 同在
        // pixi 環境的 `bin/` 底下，而 `found_here` 本來就展開
        // `.pixi/envs/*/bin`——所以要的只是這一行，不是找路那一半。
        // 它不用參數，stdio 是它的默認（`--help` 裏連一個傳輸選項都没有）。
        ("mojo".to_string(), vec![one("mojo-lsp-server", &[])]),
        // **Text files take helix's lists**: links and headings
        // (`marksman`, `markdown-oxide`), markdownlint's rules (`rumdl`), and
        // Typst's own server. Whichever is installed starts; with none, a
        // text file says nothing (the front end keeps quiet about these).
        (
            "markdown".to_string(),
            vec![
                one("marksman", &["server"]),
                one("markdown-oxide", &[]),
                one("rumdl", &["server"]),
            ],
        ),
        ("typst".to_string(), vec![one("tinymist", &[])]),
        // Warning: **python 没有那個顯然的答案**，所以它是一串。helix 給 python 列了
        // 五個（`languages.toml`：`["ty", "ruff", "jedi", "pylsp", "zuban"]`），
        // 而且每一個的命令都不一樣。填一個等於替人在五個裏猜一個，猜錯了他每次
        // 打開 `.py` 都吃一句「起不來」。
        //
        // Warning: **能講文檔的排前面，`ruff` 墊底**（量過）。helix 那個次序裏
        // `ruff` 在第二個——Warning: **它問符號一律回 `null`**：`initialize` 的
        // capabilities 裏明明寫着 `hoverProvider: true`，可它的 hover 只解釋自己的
        // 規則碼（`# noqa: E501` 那種），它是 linter 不是類型檢查器。`ruff` 和
        // `pylsp` 都裝着的機器上照 helix 的次序會挑中前者，按 `空格 k` 得到「此處
        // 未找到相關文檔」——那句話字面上是對的，錯的是名單的次序。
        //
        // Warning: **這只是繞開，不是答案。** 真正的答案是一個語言跑多個服務器
        // （#425）：ruff 的 lint 和 pylsp 的文檔本來就該同時有。
        (
            "python".to_string(),
            vec![
                one("ty", &["server"]),
                one("pylsp", &[]),
                one("jedi-language-server", &[]),
                one("ruff", &["server"]),
            ],
        ),
    ])
}

/// **The `[language.*]` commands that come filled in**: Mojo's `format`.
///
/// `mojo format -q -` reads the text on standard input and writes it back
/// formatted, helix's formatter for Mojo, so it is a `filter`: nothing is
/// saved first, and `u` takes the formatting back.
///
/// Warning: **Its `mojo` is looked for as a server is**, in the project first,
/// because Mojo is installed into a project's environment (`.pixi/envs/…/bin`
/// with pixi, `.venv/bin` with uv or pip) and seldom on `PATH`; a project's
/// own copy runs only once its folder is trusted, and a pixi one in its
/// environment. That is the front end's half (`run_for_language`).
///
/// Writing a verb replaces that one verb; `run = ""` takes it away.
pub fn factory_runners() -> HashMap<String, HashMap<String, Runner>> {
    HashMap::from([(
        "mojo".to_string(),
        HashMap::from([(
            "format".to_string(),
            Runner {
                run: "mojo format -q -".to_string(),
                kind: RunKind::Filter,
            },
        )]),
    )])
}

/// **How `:export` sets a page**: all of it, and nothing from
/// the editing window.
///
/// An export is publication, so how the draft is shown — `:vertical`,
/// `:view-hanging`, the 縱 length, `:ruby-html` — does not reach it. Each key
/// here is also a word on `:export` and `ye --export`, for one export
/// (`:export epub vertical jlreq page=A5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportConfig {
    /// Whether the page is set vertically, in 縱 from the right edge.
    pub vertical: bool,
    /// Whether 句讀 hang in the margin (標點旁置).
    pub hanging: bool,
    /// Whether HTML ruby in the source (`<ruby>漢<rt>han</rt></ruby>`) is
    /// read as ruby.
    pub ruby_html: bool,
    /// Whether Typst ruby in the source (`#ruby[漢][han]`) is read as ruby.
    pub ruby_typst: bool,
    /// Whether the brace form, `{漢字|かんじ}`, is read as ruby in a Markdown
    /// source.
    pub ruby_markdown: bool,
    /// The paper a printed copy is set on, in whole millimetres — the trim the
    /// `@media print` half of an HTML export is written for. 開本 is decided
    /// once for a book, so this is a configuration line and not a command.
    pub page: (u32, u32),
    /// How half-width letters and digits are set down a vertical HTML or
    /// EPUB page. The terminal's vertical page keeps `[editor] tatechuyoko`.
    pub vertical_latin: VerticalLatin,
    /// **The fonts an HTML or EPUB export asks for**, a CSS font
    /// list written as VS Code's `markdown.preview.fontFamily` is, so a line
    /// copied from there works here. The default is VS Code's: the system's
    /// own faces, and no third-party font named.
    pub font_family: String,
}

/// VS Code's default `markdown.preview.fontFamily`.
pub const DEFAULT_FONT_FAMILY: &str =
    "-apple-system, BlinkMacSystemFont, \"Segoe WPC\", \"Segoe UI\", system-ui, \"Ubuntu\", \"Droid Sans\", sans-serif";

impl Default for ExportConfig {
    fn default() -> ExportConfig {
        ExportConfig {
            vertical: false,
            hanging: false,
            ruby_html: true,
            ruby_typst: true,
            ruby_markdown: true,
            page: (148, 210),
            vertical_latin: VerticalLatin::default(),
            font_family: DEFAULT_FONT_FAMILY.to_string(),
        }
    }
}

/// **`[ghost_text]`: a local model's guess at the rest of the sentence**,
/// drawn in grey after the caret when the writer pauses in Insert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhostTextConfig {
    /// Whether a pause asks. Off, the action `ghost_text_ask` still asks,
    /// so a key bound to it is the way to ask only by hand.
    pub on: bool,
    /// Which server listens at `endpoint`, and so which requests it takes.
    pub server: GhostServer,
    /// Where the server listens: `http://host:port`, with a path after it
    /// when the server hangs its own from one. Nothing leaves the machine
    /// while it names this machine.
    pub endpoint: String,
    /// The model the server is to run, by its name there. Ollama needs one;
    /// `llama-server` runs the model it was started with and ignores it.
    pub model: String,
    /// How long the keys are still before the model is asked, in
    /// milliseconds.
    pub pause: usize,
    /// Whether the text after the caret goes too, for a model trained to
    /// fill in the middle.
    pub infill: bool,
}

/// Where `llama-server` listens unless told otherwise.
pub const DEFAULT_GHOST_ENDPOINT: &str = "http://127.0.0.1:8080";

impl Default for GhostTextConfig {
    fn default() -> GhostTextConfig {
        GhostTextConfig {
            on: false,
            server: GhostServer::default(),
            endpoint: DEFAULT_GHOST_ENDPOINT.to_string(),
            model: String::new(),
            pause: 500,
            infill: false,
        }
    }
}

/// **`[ghost_text] server`**: which program answers at the endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GhostServer {
    /// llama.cpp's `llama-server`: `/completion`, and `/infill` to fill in
    /// the middle.
    #[default]
    Llama,
    /// Ollama: `/api/generate`, with a model named.
    Ollama,
}

impl GhostServer {
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["llama", "ollama"];

    /// Read a name, or `None` for a typo.
    pub fn parse(word: &str) -> Option<GhostServer> {
        match word {
            "llama" => Some(GhostServer::Llama),
            "ollama" => Some(GhostServer::Ollama),
            _ => None,
        }
    }
}

/// **`[export] vertical_latin`**: how a vertical export sets
/// half-width letters and digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalLatin {
    /// Every run of letters and digits, with the half-width marks joined to
    /// it, turned a quarter turn clockwise, and every inline formula too.
    #[default]
    Turn,
    /// As JLREQ and clreq set them: words turned, capitals and single letters
    /// upright one to a square, two digits across in one square (縱中橫),
    /// longer numbers turned; a one-character formula or a numeric fraction
    /// upright.
    Jlreq,
}

impl VerticalLatin {
    /// The names the config writes, in the order a complaint lists them.
    pub const NAMES: &'static [&'static str] = &["turn", "jlreq"];

    /// Read a name, or `None` for a typo.
    pub fn parse(word: &str) -> Option<VerticalLatin> {
        match word {
            "turn" => Some(VerticalLatin::Turn),
            "jlreq" => Some(VerticalLatin::Jlreq),
            _ => None,
        }
    }
}

/// The trim a `[export] page` line names, in millimetres.
///
/// Names first, because a writer says 32開 and not 130 × 184; then a literal
/// `寬x高`, because the list of names a printer uses is longer than any list
/// kept here and a writer holding a sample copy can measure it.
/// **`[editor] language_key` as a shape**, before a front end turns it into a
/// key event (#339).
///
/// `off`, `F1`–`F12`, `C-<char>`, `A-<char>`. The grammar lives here because
/// this is the layer that can *complain* about a misspelling, and a second copy
/// in the front end would be a second answer.
///
/// Warning: **a misspelt name must not pass for `off`**: `language_key =
/// "!!!nonsense"` would take the 中英 key away and say nothing, while the
/// settings panel showed the typo back as though it had been understood. The
/// doc on the front end's own reader promises (#339) that 「the start-up line
/// says which key there is」; this is that line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageKey {
    /// No stand-in key at all.
    Off,
    /// `F1`–`F12`.
    Function(u8),
    /// `C-<char>`.
    Ctrl(char),
    /// `A-<char>`.
    Alt(char),
}

impl LanguageKey {
    /// Read the name, or `None` when it is not one of the four shapes.
    pub fn parse(name: &str) -> Option<LanguageKey> {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("off") {
            return Some(LanguageKey::Off);
        }
        if let Some(n) = name
            .strip_prefix(['F', 'f'])
            .and_then(|d| d.parse::<u8>().ok())
        {
            return (1..=12).contains(&n).then_some(LanguageKey::Function(n));
        }
        let (mods, rest) = name.split_once('-')?;
        let mut chars = rest.chars();
        let c = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        match mods {
            "C" | "c" => Some(LanguageKey::Ctrl(c)),
            "A" | "a" => Some(LanguageKey::Alt(c)),
            _ => None,
        }
    }
}

/// The trim a page name or a `寬x高` names, in millimetres.
///
/// Warning: **`yumete_core::export::Paper::named` reads the same names** for
/// `:export page=…`, and `yumete-tui/tests/suite/page_names.rs` holds the two
/// to one answer: this crate cannot see that one.
pub fn parse_page(value: &str) -> Option<(u32, u32)> {
    let name = value.trim().to_ascii_lowercase();
    let named = match name.as_str() {
        "a4" => (210, 297),
        "a5" => (148, 210),
        "a6" => (105, 148),
        "b5" => (176, 250),
        "b6" => (125, 176),
        "letter" => (216, 279),
        // The 開本 a Chinese book is actually printed at. 開 is how many
        // leaves the sheet is cut into, so a bigger number is a smaller book.
        "16k" | "16開" | "16开" => (185, 260),
        "32k" | "32開" | "32开" => (130, 184),
        "d32k" | "大32開" | "大32开" => (140, 203),
        _ => (0, 0),
    };
    if named != (0, 0) {
        return Some(named);
    }
    let (w, h) = name.split_once(['x', '*', '×'])?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    // A page with no area is not a page. Refusing here rather than clamping
    // leaves the default standing, which is what every other unreadable line
    // in this file does.
    (w > 0 && h > 0).then_some((w, h))
}

/// The 上屏方式 a config line names, in yume's own spelling — or `None` when it
/// names none of them.
///
/// `auto` is 唯一 under the name the habit uses for it (自動上屏); the other
/// three are `CommitStrategy::from_str_tag`'s, so a value written here means
/// the same thing in the input method's own panel on every platform.
fn commit_tag(written: &str) -> Option<&'static str> {
    match written {
        // **`default` is a word, and it means 「leave it unset」**. Written
        // down it resolves to `None`, exactly as leaving the key out does —
        // which is what the setting means: 「這個方案自己說了算」. Without it
        // there is no way back: once an 上屏方式 is set, only editing the file
        // by hand takes it off again.
        "default" => None,
        "delayed" => Some("delayed"),
        "unique" | "auto" => Some("unique"),
        "fluency" => Some("fluency"),
        _ => None,
    }
}

/// Whether a written 上屏方式 is a word at all — `default` resolves to nothing
/// and is still spelt right, so [`commit_tag`] alone cannot answer this.
fn commit_is_a_word(written: &str) -> bool {
    written == "default" || commit_tag(written).is_some()
}

impl Config {
    /// Load the global config, then apply the nearest per-project override.
    pub fn load() -> Config {
        Config::load_reporting().0
    }

    /// **同上，但從 `from` 那裏往上找項目配置**。
    ///
    /// Warning: 不是從**進程的 cwd** 往上走——`ye ~/書/三體/卷一/第一章.md` 在
    /// `/tmp` 敲的時候，編輯器的根算出來是 `~/書/三體`，而從 cwd 找就一個
    /// `.yumete/config.toml` 都載不到。命令行說了一個地方，那就從那裏找。
    pub fn load_reporting_from(from: &Path) -> (Config, Vec<String>) {
        Config::load_reporting_in(Some(from), "")
    }

    /// **[`Config::load_reporting_from`], and `session` over both files**:
    /// the values `:set key value` gave for this run, TOML as the files
    /// write it, read last so they win and never written to disk.
    pub fn load_reporting_from_with(from: &Path, session: &str) -> (Config, Vec<String>) {
        Config::load_reporting_in(Some(from), session)
    }

    /// Load the config, and say what went wrong while loading it.
    ///
    /// A config file that does not parse — a typo in a key name, a missing
    /// quote — is never dropped in silence, where the only sign would be that
    /// a setting did not take. Unknown keys are errors for the same reason:
    /// `zong_lenght = 24` must say so rather than look like a setting that does
    /// not work. Each problem is one line, ready for the status bar.
    pub fn load_reporting() -> (Config, Vec<String>) {
        Config::load_reporting_in(None, "")
    }

    fn load_reporting_in(from: Option<&Path>, session: &str) -> (Config, Vec<String>) {
        let global = config_dir().join("config.toml");
        let here = match from {
            Some(from) => Some(from.to_path_buf()),
            None => env::current_dir().ok(),
        };
        let local = here.as_deref().and_then(local_config_path);
        Config::load_layers(&global, local.as_deref(), session)
    }

    /// **The global file, the project file over it, and `session` over both.**
    fn load_layers(global: &Path, local: Option<&Path>, session: &str) -> (Config, Vec<String>) {
        let mut raw = RawConfig::default();
        let mut problems = Vec::new();

        match Self::read_config(global) {
            Ok(Some(text)) => match toml::from_str::<RawConfig>(&text) {
                Ok(parsed) => raw.merge(parsed),
                Err(err) => problems.push(Self::describe(global, &err, false)),
            },
            Ok(None) => {}
            Err(why) => problems.push(why),
        }

        if let Some(local) = local {
            let read = Self::read_config(local);
            if let Err(why) = &read {
                problems.push(why.clone());
            }
            if let Ok(Some(text)) = read {
                match toml::from_str::<RawConfig>(&text) {
                    Ok(mut parsed) => {
                        // **`screenshot` runs through a shell**, and a
                        // `.yumete/` directory travels with a manuscript —
                        // cloned, unzipped, handed over by a collaborator.
                        // So a project does not get to set it. Said out
                        // loud rather than dropped, or a writer whose own
                        // line stopped working would never learn why.
                        if parsed.editor.screenshot.take().is_some() {
                            problems.push(said(
                                    format!("{}：screenshot 只认全域设定——它经过 shell", local.display()),
                                    format!("{}：screenshot 只認全域設定——它經過 shell", local.display()),
                                    format!(
                                        "{}: screenshot is read from the global config only, since it runs through the shell",
                                        local.display()
                                    ),
                                ));
                        }
                        // Warning: **鍵位表也只認全域。** screenshot 不是
                        // 唯一能跑命令的一條：
                        // `[keys.normal]` 右邊**可以直接是一行命令行**（`:`
                        // 開頭那一檔；一串按鍵裏也放得下一行）。實測——本地
                        // 配置寫
                        //
                        // ```toml
                        // [keys.normal]
                        // "zz" = ":w\n"
                        // ```
                        //
                        // 按一下 `zz`，狀態欄真的報「存了 s.md」。換成
                        // `":!<任意命令>\n"` 走的就是 `$SHELL -c`：**不必敲
                        // 任何命令，一個普通按鍵就夠**，而那個 `.yumete/` 是
                        // 跟着別人的稿子進來的。
                        //
                        // 「鍵位表只認全局」：鍵位是**個人
                        // 習慣**，不是項目屬性。
                        let bound = !parsed.keys.normal.is_empty()
                            || !parsed.keys.select.is_empty()
                            || !parsed.keys.insert.is_empty()
                            || !parsed.keys.table.is_empty()
                            || !parsed.keys.prompt.is_empty()
                            || !parsed.keys.picker.is_empty()
                            || !parsed.keys.picker_list.is_empty()
                            || !parsed.keys.sidebar.is_empty()
                            || !parsed.keys.field.is_empty()
                            || !parsed.keys.preview.is_empty()
                            || !parsed.keys.helix.is_empty()
                            || !parsed.keys.vim.is_empty();
                        if bound {
                            parsed.keys.normal.clear();
                            parsed.keys.select.clear();
                            parsed.keys.insert.clear();
                            parsed.keys.table.clear();
                            // A prompt's `Enter` runs a command line too.
                            parsed.keys.prompt.clear();
                            parsed.keys.picker.clear();
                            parsed.keys.picker_list.clear();
                            parsed.keys.sidebar.clear();
                            parsed.keys.field.clear();
                            parsed.keys.preview.clear();
                            // One keymap's own lines are key bindings too.
                            parsed.keys.helix = RawKeymapKeys::default();
                            parsed.keys.vim = RawKeymapKeys::default();
                            problems.push(said(
                                    format!(
                                        "{}：[keys.normal] 只认全域设定——一串按键里放得下一整行命令行",
                                        local.display()
                                    ),
                                    format!(
                                        "{}：[keys.normal] 只認全域設定——一串按鍵裏放得下一整行命令行",
                                        local.display()
                                    ),
                                    format!(
                                        "{}: [keys.normal] is read from the global config only, since a string of keys can hold a whole command line",
                                        local.display()
                                    ),
                                ));
                        }
                        Self::drop_programs(&mut parsed, local, &mut problems);
                        raw.merge(parsed);
                    }
                    Err(err) => problems.push(Self::describe(local, &err, true)),
                }
            }
        }
        if !session.is_empty() {
            match toml::from_str::<RawConfig>(session) {
                Ok(parsed) => raw.merge(parsed),
                Err(err) => problems.push(format!(
                    ":set: {}",
                    err.message().lines().next().unwrap_or_default()
                )),
            }
        }

        Self::complain_about(&raw, &mut problems);
        let config = raw.into_config_saying(&mut problems);
        (config, problems)
    }

    /// **A project file names no program**: its `[lsp.*]` and `[language.*]`
    /// are dropped, and each of the two it wrote is said once.
    ///
    /// Warning: **整節都丟，不留「無害」的那幾格。** `[lsp.*]` 的 `command`
    /// 一打開對應的檔就啓動，`[language.*]` 的 `run` 按一個鍵就跑；而 `args`
    /// 與 `config` 雖然不是程序名，卻決定那個全局程序做什麼——rust-analyzer 的
    /// `check.overrideCommand` 就是一條任意命令行，寫在 `config` 裏照樣跑。
    /// `kind` 單獨留下沒有意義。所以兩節只認全局，同鍵位表、同 `screenshot`。
    fn drop_programs(parsed: &mut RawConfig, local: &Path, problems: &mut Vec<String>) {
        let lsp: Vec<String> = parsed.lsp.drain().map(|(name, _)| name).collect();
        let language: Vec<String> = parsed.language.drain().map(|(name, _)| name).collect();
        for (section, mut names) in [("lsp", lsp), ("language", language)] {
            if names.is_empty() {
                continue;
            }
            names.sort();
            let headers: Vec<String> = names.iter().map(|n| format!("[{section}.{n}]")).collect();
            let path = local.display();
            let one = headers.len() == 1;
            // 草稿
            problems.push(said(
                format!(
                    "{path}：{} 只认全域设定——{}指定要运行的程序",
                    headers.join("、"),
                    if one { "它" } else { "它们" }
                ),
                format!(
                    "{path}：{} 只認全域設定——{}指定要運行的程序",
                    headers.join("、"),
                    if one { "它" } else { "它們" }
                ),
                format!(
                    "{path}: {} {} read from the global config only, since {} a program to run",
                    headers.join(", "),
                    if one { "is" } else { "are" },
                    if one { "it names" } else { "each names" }
                ),
            ));
        }
    }

    /// **What is wrong with the values, once the file has parsed.**
    ///
    /// Warning: **這一段不許長在 `load_reporting_in` 的肚子裏**：那樣它只在「開機
    /// 讀磁盤上那兩個檔」那條路上跑得到，`from_toml_saying` 看不見它，編輯器裏
    /// 對着 `config.toml` 現查的那一支也看不見——查出來的東西比開機那一行少一半，
    /// 而兩邊說的本該是同一句話。
    ///
    /// 和 [`RawConfig::into_config_saying`] 的分工：那一支一邊造 `Config` 一邊
    /// 說話（鉗住的數目、裝不上的綁定），這一支只看 `raw`，不造東西。
    fn complain_about(raw: &RawConfig, problems: &mut Vec<String>) {
        // A setting that is gone is said out loud, not dropped: a reader whose
        // `segmentation_threshold = 50` stopped doing anything would have no
        // way to find out that the question is now spelled `word_level`.
        if raw.editor.segmentation_threshold.is_some() {
            problems.push(said(
                "segmentation_threshold 已经没有了——改成 word_level = \"strict\"/\"balanced\"/\"full\"".to_string(),
                "segmentation_threshold 已經没有了——改成 word_level = \"strict\"/\"balanced\"/\"full\"".to_string(),
                "segmentation_threshold is gone: write word_level = \"strict\"/\"balanced\"/\"full\"".to_string(),
            ));
        }
        // On/off is `word_mark`'s `off`.
        if raw.editor.show_segmentation.is_some() {
            problems.push(said(
                "show_segmentation 已经没有了——改成 word_mark = \"off\"".to_string(),
                "show_segmentation 已經没有了——改成 word_mark = \"off\"".to_string(),
                "show_segmentation is gone: write word_mark = \"off\"".to_string(),
            ));
        }
        // Both ruby syntaxes are always read, so the key does nothing; it is gone
        // rather than kept as a switch that cannot switch.
        if raw.editor.ruby_dialects.is_some() {
            problems.push(said(
                "ruby_dialects 已经没有了——两种注音写法本来就都认".to_string(),
                "ruby_dialects 已經没有了——兩種注音寫法本來就都認".to_string(),
                "ruby_dialects is gone: both ruby syntaxes are always read".to_string(),
            ));
        }
        // **`except` is `[lsp."*"]`'s alone**: on a language it would read as
        // 「not this language」, which that language says with `command = ""`.
        let mut excepting: Vec<&String> = raw
            .lsp
            .iter()
            .filter(|(language, servers)| {
                language.as_str() != EVERY_LANGUAGE
                    && match servers {
                        RawServers::One(one) => !one.except.is_empty(),
                        RawServers::Any(all) => all.iter().any(|one| !one.except.is_empty()),
                    }
            })
            .map(|(language, _)| language)
            .collect();
        excepting.sort();
        for language in excepting {
            problems.push(said(
                format!("[lsp.{language}] 的 except 不起作用——except 只写在 [lsp.\"*\"] 里；关掉 {language} 自己的服务器写 command = \"\""),
                format!("[lsp.{language}] 的 except 不起作用——except 只寫在 [lsp.\"*\"] 裏；關掉 {language} 自己的服務器寫 command = \"\""),
                format!("except in [lsp.{language}] does nothing: except belongs in [lsp.\"*\"]; to turn off {language}'s own servers write command = \"\""),
            ));
        }

        // …and a setting that changed **shape** is said out loud too.
        // `tatechuyoko` is a count, and a switch written for it is not taken:
        // 「on」 does not say how many half-width characters share the slot, and guessing two for it would quietly make
        // that decision for a reader who asked for a longer group.
        if let Some(RawTatechuyoko::Switch(on)) = raw.editor.tatechuyoko {
            problems.push(said(
                format!(
                    "tatechuyoko = {on} 现在要写成一个数——一格装几个半角字，{TATECHUYOKO_CLASSIC} 是老办法，最多 {TATECHUYOKO_MAX}，0 是关"
                ),
                format!(
                    "tatechuyoko = {on} 現在要寫成一個數——一格裝幾個半角字，{TATECHUYOKO_CLASSIC} 是老辦法，最多 {TATECHUYOKO_MAX}，0 是關"
                ),
                format!(
                    "tatechuyoko = {on} is now a number: how many half-width characters share a cell; {TATECHUYOKO_CLASSIC} is the old way, at most {TATECHUYOKO_MAX}, 0 is off"
                ),
            ));
        }

        // A misspelt 上屏方式 is otherwise a setting that silently does nothing,
        // which is the failure this whole function exists to end. The value is
        // dropped either way — `into_config` reads it through the same list —
        // and this is where it is said out loud.
        check_word(
            problems,
            "[ime] commit",
            &raw.ime.commit,
            |w| commit_is_a_word(w).then_some(()),
            COMMIT_NAMES,
        );

        // A misspelt margin reads as the factory one, which is a setting that
        // silently does nothing — so it is named here.
        let margins: Vec<&str> = Margin::ALL.into_iter().map(|m| m.name()).collect();
        check_word(
            problems,
            "[editor] margin",
            &raw.editor.margin,
            Margin::parse,
            &margins,
        );

        // **打錯的設定要出聲：這二十六格也是**。
        //
        // 底下那條規矩之外的兩族：
        //
        // - **二十四個顏色格**（`[theme]` 的品色；候選框跟主題走，没有自己的
        //   `[panel] ink`／`paper`）。
        //   寫錯一個色，`parse_hex` 回 `None`，`into_config` 那一支就留着主題自己的
        //   顏色——而「留着主題的顏色」和「這一行没生效」在屏幕上一模一樣。
        // - **七個有閉合詞表的格**：`theme.ground`／`status_bar`、`editor.layout`／
        //   `tabs`／`word_level`／`word_mark`。
        //
        // ⚠ `editor.language_key` 還没補：那個字串是前端的鍵盤解析器認的
        //   （`C-^` 這種寫法），這一層看不見它認不認。
        for (key, written, _) in COLOUR_KEYS {
            if let Some(word) = written(&raw.theme).as_deref() {
                if parse_hex(word).is_none() {
                    problems.push(said(
                        format!("[theme] {key} = \"{word}\" 只能是一个 #RRGGBB"),
                        format!("[theme] {key} = \"{word}\" 只能是一個 #RRGGBB"),
                        format!("[theme] {key} = \"{word}\": only a #RRGGBB colour"),
                    ));
                }
            }
        }
        check_word(
            problems,
            "[theme] ground",
            &raw.theme.ground,
            Ground::parse,
            Ground::NAMES,
        );
        check_word(
            problems,
            "[theme] status_bar",
            &raw.theme.status_bar,
            StatusBar::parse,
            StatusBar::NAMES,
        );
        check_word(
            problems,
            "[editor] layout",
            &raw.editor.layout,
            yumete_cjk::Layout::parse,
            yumete_cjk::Layout::NAMES,
        );
        check_word(
            problems,
            "[editor] tabs",
            &raw.editor.tabs,
            Tabs::parse,
            Tabs::NAMES,
        );
        check_word(
            problems,
            "[editor] icons",
            &raw.editor.icons,
            Icons::parse,
            Icons::NAMES,
        );
        check_word(
            problems,
            "[editor] word_level",
            &raw.editor.word_level,
            yumete_cjk::WordLevel::parse,
            yumete_cjk::WordLevel::NAMES,
        );
        let mut marks = vec!["off"];
        marks.extend_from_slice(yumete_cjk::WordMark::NAMES);
        check_word(
            problems,
            "[editor] word_mark",
            &raw.editor.word_mark,
            |w| (w == "off" || yumete_cjk::WordMark::parse(w).is_some()).then_some(()),
            &marks,
        );
        check_word(
            problems,
            "[editor] vertical_keys",
            &raw.editor.vertical_keys,
            yumete_cjk::VerticalKeys::parse,
            yumete_cjk::VerticalKeys::NAMES,
        );

        // **打錯的設定要出聲，不許默默退回出廠值**。
        //
        // 這一族底下每一條的形狀都一樣：`parse` 回 `None` 就落回缺省，而落回缺省
        // 和「這個設定不管用」在屏幕上長得一模一樣。這個檔自己的文檔寫着它存在的
        // 理由就是終結這件事。
        if let Some(word) = raw.theme.name.as_deref() {
            if !word.trim().is_empty() && ThemeConfig::named(word).is_none() {
                problems.push(said(
                    format!("[theme] name = \"{word}\" 不是主题的名字——:theme 按一下 Tab 看有哪些"),
                    format!("[theme] name = \"{word}\" 不是主題的名字——:theme 按一下 Tab 看有哪些"),
                    format!("[theme] name = \"{word}\" is not a theme; :theme and Tab list them"),
                ));
            }
        }
        check_word(
            problems,
            "[theme] mode",
            &raw.theme.mode,
            Mode::parse,
            Mode::NAMES,
        );
        if let Some(word) = raw.editor.line_numbers.as_deref() {
            // ⚠️ `parse_line_numbers` 不回 `Option`——**任何**一個詞都成了
            // `absolute`，所以這一格的判準要寫在這裏。
            let known = ["absolute", "abs", "relative", "rel", "none", "off", "false"];
            let word = word.trim();
            if !known.contains(&word.to_ascii_lowercase().as_str()) {
                problems.push(one_of("[editor] line_numbers", word, LINE_NUMBER_NAMES));
            }
        }
        check_word(
            problems,
            "[editor] ambiguous_width",
            &raw.editor.ambiguous_width,
            Ambiguity::parse,
            Ambiguity::NAMES,
        );
        // Warning: **`LANGUAGES` is copied from `yumete_core::messages::Language::parse`**,
        // because this crate does not depend on that one. A spelling added
        // there is added here. `auto` is the factory value (follow the locale).
        let languages: Vec<&str> = LANGUAGES.iter().map(|(name, _)| *name).collect();
        check_word(
            problems,
            "[editor] language",
            &raw.editor.language,
            |w| {
                let written = w.trim().to_ascii_lowercase();
                let known = LANGUAGES
                    .iter()
                    .any(|(name, aliases)| *name == written || aliases.contains(&written.as_str()));
                (written.is_empty() || known).then_some(())
            },
            &languages,
        );
        check_word(
            problems,
            "[panel] display",
            &raw.panel.display,
            PanelDisplay::parse,
            PanelDisplay::NAMES,
        );
        check_word(
            problems,
            "[panel] inline_preedit",
            &raw.panel.inline_preedit,
            InlinePreedit::parse,
            InlinePreedit::NAMES,
        );
        check_word(
            problems,
            "[export] vertical_latin",
            &raw.export.vertical_latin,
            VerticalLatin::parse,
            VerticalLatin::NAMES,
        );
        check_word(
            problems,
            "[ghost_text] server",
            &raw.ghost_text.server,
            GhostServer::parse,
            GhostServer::NAMES,
        );

        match &raw.keys.preset {
            Some(toml::Value::String(word)) if KeyPreset::parse(word).is_none() => {
                problems.push(one_of("[keys] preset", word, KeyPreset::NAMES));
            }
            Some(toml::Value::String(_)) | None => {}
            Some(other) => problems.push(one_of(
                "[keys] preset",
                &other.to_string(),
                KeyPreset::NAMES,
            )),
        }
        if let Some(other) = raw.keys.inherit.as_ref().filter(|v| !v.is_bool()) {
            problems.push(said(
                format!("[keys] inherit = {other}：只能是 true 或 false"),
                format!("[keys] inherit = {other}：只能是 true 或 false"),
                format!("[keys] inherit = {other}: only true or false"),
            ));
        }
        // The flavour is a level, not a switch. No alias for a switch written
        // for it: it is said, with the word that does what it means.
        match &raw.keys.flavor {
            Some(toml::Value::Boolean(on)) => {
                let word = match on {
                    true => "full",
                    false => "off",
                };
                problems.push(said(
                    format!("[keys] flavor = {on}：风味现在分三档，改写成 flavor = \"{word}\""),
                    format!("[keys] flavor = {on}：風味現在分三檔，改寫成 flavor = \"{word}\""),
                    format!("[keys] flavor = {on}: the flavour has three levels now; write flavor = \"{word}\""),
                ));
            }
            Some(toml::Value::String(word)) if FlavorLevel::parse(word).is_none() => {
                problems.push(one_of("[keys] flavor", word, FlavorLevel::NAMES));
            }
            Some(toml::Value::String(_)) | None => {}
            Some(other) => problems.push(one_of(
                "[keys] flavor",
                &other.to_string(),
                FlavorLevel::NAMES,
            )),
        }
        for (id, on) in &raw.keys.flavor_items {
            if FLAVOR_ITEMS_AS_SETTINGS.contains(&id.as_str()) && on.is_bool() {
                continue;
            }
            if FlavorItem::parse(id).is_none() {
                let ids = FlavorItem::ids();
                problems.push(said(
                    format!(
                        "[keys.flavor_items] {id}：没有这一项，只能是 {}",
                        ids.join("、")
                    ),
                    format!(
                        "[keys.flavor_items] {id}：没有這一項，只能是 {}",
                        ids.join("、")
                    ),
                    format!(
                        "[keys.flavor_items] {id}: no such item; only {}",
                        ids.join(", ")
                    ),
                ));
            } else if !on.is_bool() {
                problems.push(said(
                    format!("[keys.flavor_items] {id} = {on}：只能是 true 或 false"),
                    format!("[keys.flavor_items] {id} = {on}：只能是 true 或 false"),
                    format!("[keys.flavor_items] {id} = {on}: only true or false"),
                ));
            }
        }

        check_word(
            problems,
            "[editor] tab_inserts",
            &raw.editor.tab_inserts,
            |w| matches!(w, "spaces" | "tab").then_some(()),
            TAB_INSERTS_NAMES,
        );
        check_word(
            problems,
            "[editor] whitespace",
            &raw.editor.whitespace,
            |w| WHITESPACE_WORDS.contains(&w).then_some(()),
            WHITESPACE_WORDS,
        );
        check_word(
            problems,
            "[editor] selection_highlight_case",
            &raw.editor.selection_highlight_case,
            |w| SELECTION_HIGHLIGHT_CASE_WORDS.contains(&w).then_some(()),
            SELECTION_HIGHLIGHT_CASE_WORDS,
        );
        check_word(
            problems,
            "[editor] end_of_line_diagnostics",
            &raw.editor.end_of_line_diagnostics,
            eol_diagnostics_word,
            EOL_DIAGNOSTIC_WORDS,
        );
        // A misspelt `system` reads as `auto`, which is the opposite of what
        // somebody writing `keep` wanted.
        check_word(
            problems,
            "[ime] system",
            &raw.ime.system,
            |w| SystemImePolicy::is_written(w).then_some(()),
            SYSTEM_IME_NAMES,
        );
        check_word(
            problems,
            "[ime] others",
            &raw.ime.others,
            |w| OTHER_IME_NAMES.contains(&w.trim()).then_some(()),
            OTHER_IME_NAMES,
        );

        // 草稿: the Chinese of the ones below.
        match raw.editor.show_chaifen.as_ref().and_then(toml::Value::as_bool) {
            Some(true) => problems.push(said(
                "[editor] show_chaifen 已经没有了，改写成 [ime] annotation = \"double\"".to_string(),
                "[editor] show_chaifen 已經没有了，改寫成 [ime] annotation = \"double\"".to_string(),
                "[editor] show_chaifen is gone; write [ime] annotation = \"double\"".to_string(),
            )),
            _ if raw.editor.show_chaifen.is_some() => problems.push(said(
                "[editor] show_chaifen 已经没有了，删掉这一行就是（出厂不显示注解）".to_string(),
                "[editor] show_chaifen 已經没有了，刪掉這一行就是（出廠不顯示注解）".to_string(),
                "[editor] show_chaifen is gone; delete the line (no annotation is the factory setting)".to_string(),
            )),
            _ => {}
        }
        let modes = annotation_modes_from(&raw.ime.annotation_modes);
        if let Some(word) = raw.ime.annotation.as_deref() {
            let words = annotation_words(&modes);
            if !words.iter().any(|w| w == word) {
                let names: Vec<&str> = words.iter().map(String::as_str).collect();
                problems.push(one_of("[ime] annotation", word, &names));
            }
        }
        for (name, ticks) in &raw.ime.annotation_modes {
            let Some(ticks) = ticks.as_table() else {
                problems.push(said(
                    format!("[ime.annotation_modes] {name}：要写成一张表，每一栏 true 或 false"),
                    format!("[ime.annotation_modes] {name}：要寫成一張表，每一欄 true 或 false"),
                    format!("[ime.annotation_modes] {name}: a table of fields, each true or false"),
                ));
                continue;
            };
            if !annotation_name_usable(name) {
                problems.push(said(
                    format!("[ime.annotation_modes] {name}：这个名字用不了（off、next 和带点的名字不行），跳过了"),
                    format!("[ime.annotation_modes] {name}：這個名字用不了（off、next 和帶點的名字不行），跳過了"),
                    format!("[ime.annotation_modes] {name}: a mode cannot be called that (off, next, or a name with a dot); skipped"),
                ));
                continue;
            }
            for (field, on) in ticks {
                if !ANNOTATION_FIELDS.contains(&field.as_str()) {
                    problems.push(said(
                        format!(
                            "[ime.annotation_modes.{name}] {field}：没有这一栏，只能是 {}",
                            ANNOTATION_FIELDS.join("、")
                        ),
                        format!(
                            "[ime.annotation_modes.{name}] {field}：没有這一欄，只能是 {}",
                            ANNOTATION_FIELDS.join("、")
                        ),
                        format!(
                            "[ime.annotation_modes.{name}] {field}: no such field; only {}",
                            ANNOTATION_FIELDS.join(", ")
                        ),
                    ));
                } else if !on.is_bool() {
                    problems.push(said(
                        format!(
                            "[ime.annotation_modes.{name}] {field} = {on}：只能是 true 或 false"
                        ),
                        format!(
                            "[ime.annotation_modes.{name}] {field} = {on}：只能是 true 或 false"
                        ),
                        format!("[ime.annotation_modes.{name}] {field} = {on}: only true or false"),
                    ));
                }
            }
        }

        // A command a language declares that will not do what it says is a
        // problem *about the config*, named here rather than discovered when
        // the key is pressed. Both maps are walked in name order, so the
        // same file says its problems in the same order every time.
        let mut languages: Vec<_> = raw.language.iter().collect();
        languages.sort_by(|a, b| a.0.cmp(b.0));
        for (language, verbs) in languages {
            let mut verbs: Vec<_> = verbs.iter().collect();
            verbs.sort_by(|a, b| a.0.cmp(b.0));
            for (verb, runner) in verbs {
                // `run = ""` takes a verb away; there is nothing to check.
                if runner.run.trim().is_empty() {
                    continue;
                }
                let checked = Runner {
                    run: runner.run.clone(),
                    kind: RunKind::parse(runner.kind.as_deref().unwrap_or("")).unwrap_or_default(),
                };
                if RunKind::parse(runner.kind.as_deref().unwrap_or("")).is_none() {
                    problems.push(one_of(
                        &format!("[language.{language}] {verb}: kind"),
                        runner.kind.as_deref().unwrap_or(""),
                        RunKind::NAMES,
                    ));
                } else if let Some(fault) = checked.fault() {
                    problems.push(format!("[language.{language}] {verb}: {fault}"));
                }
            }
        }
    }

    /// Read a config file: its text, `None` when there is no such file, and a
    /// sentence when there is one that cannot be read.
    ///
    /// Warning: **一個讀不出來的配置不許一聲不吭**。寫成 `if let Ok(text) =
    /// fs::read_to_string(…)` 的話，一份存成 UTF-16 的 `config.toml`（記事本的
    /// 「Unicode」就是這個）**存在、讀不了、什麼都不說**——編輯器照出廠設定開
    /// 起來，而唯一的跡象是「設定没生效」。[`Config::load_reporting`] 的文檔說
    /// 的正是不許這樣。
    ///
    /// 權限不對、是個目錄、讀到一半壞了，同理。
    fn read_config(path: &Path) -> Result<Option<String>, String> {
        match fs::read(path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("{}: {err}", path.display())),
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => Ok(Some(text)),
                Err(err) => Err(format!("{}: {err}", path.display())),
            },
        }
    }

    /// **說「整份没生效」，不只說哪一個鍵錯了**：「{本地|全局}配置檔出錯，使用
    /// 出廠設置」。
    ///
    /// TOML 要麼整份成要麼整份敗，而每個 `Raw*` 都帶 `deny_unknown_fields`——所以
    /// **一處打錯 ＝ 這個檔一條都不生效**。只提打錯的那一個鍵的話，讀者改完它，
    /// 另外四十項又一起回來了，而他從頭到尾不知道剛纔它們全没生效。量過的
    /// 樣子：`[editor]` 四行裏只有 `zong_length` 打成了 `zong_lenght`，屏幕上是橫排
    /// 帶行號——上面 `layout = "vertical"` 和 `line_numbers = "none"` 兩項都没生效。
    fn describe(path: &Path, err: &toml::de::Error, local: bool) -> String {
        // toml's message names the offending key and what was expected instead;
        // its first line is the part a status bar has room for.
        let detail = err.message().lines().next().unwrap_or("could not be read");
        let which = match local {
            true => "本地",
            false => "全局",
        };
        said(
            format!(
                "{which}配置档出错，使用出厂设置。{}: {detail}",
                path.display()
            ),
            format!(
                "{which}配置檔出錯，使用出廠設置。{}: {detail}",
                path.display()
            ),
            format!(
                "The {} config file has an error; the factory settings are in use. {}: {detail}",
                match local {
                    true => "local",
                    false => "global",
                },
                path.display()
            ),
        )
    }

    /// Parse one source **and keep what it had to say**.
    ///
    /// `from_toml` throws the complaints away (it is a test helper and two
    /// callers want only the values). This is the entry the domain test uses:
    /// 「每一項聲明的域，配置那一頭真的攔得住嗎」。
    ///
    /// **Both halves of the loader's checking**, as at start-up: what
    /// `complain_about` reads off the values as written, then what
    /// building the `Config` had to clamp or drop.
    #[doc(hidden)]
    pub fn from_toml_saying(source: &str) -> (Config, Vec<String>) {
        let mut problems = Vec::new();
        let raw = toml::from_str::<RawConfig>(source).unwrap_or_default();
        Self::complain_about(&raw, &mut problems);
        let config = raw.into_config_saying(&mut problems);
        (config, problems)
    }

    /// Parse a single TOML source (used for a one-file config or in tests).
    pub fn from_toml(source: &str) -> Config {
        toml::from_str::<RawConfig>(source)
            .unwrap_or_default()
            .into_config()
    }

    /// Merge a `global` then a `local` TOML source.
    #[cfg(test)]
    pub fn from_sources(global: Option<&str>, local: Option<&str>) -> Config {
        let mut raw = RawConfig::default();
        if let Some(g) = global {
            if let Ok(parsed) = toml::from_str::<RawConfig>(g) {
                raw.merge(parsed);
            }
        }
        if let Some(l) = local {
            if let Ok(parsed) = toml::from_str::<RawConfig>(l) {
                raw.merge(parsed);
            }
        }
        raw.into_config()
    }
}

/// The user's home directory.
///
/// `HOME` everywhere, and `USERPROFILE` as well on Windows, where a plain
/// `cmd.exe` sets only the latter — a shell that sets `HOME` (Git Bash, MSYS)
/// still wins, because somebody who set it meant it.
fn home_dir() -> Option<PathBuf> {
    if let Ok(home) = env::var("HOME") {
        if !home.is_empty() {
            return Some(PathBuf::from(home));
        }
    }
    #[cfg(windows)]
    if let Ok(home) = env::var("USERPROFILE") {
        if !home.is_empty() {
            return Some(PathBuf::from(home));
        }
    }
    None
}

/// `~` at the front of a path, the way a shell would read it.
///
/// Bare `~` as well as `~/…` — and `~\…` too on Windows, where a path typed
/// into a config file is as likely to have been copied out of Explorer as
/// typed into a shell. An unknown home is left alone rather than guessed at:
/// a path that still says `~` is a path somebody can see is wrong.
pub fn expand_tilde(path: &str) -> String {
    let rest = if path == "~" {
        ""
    } else if let Some(rest) = path.strip_prefix("~/") {
        rest
    } else if cfg!(windows) && path.starts_with("~\\") {
        &path[2..]
    } else {
        return path.to_string();
    };
    match home_dir() {
        Some(home) => home.join(rest).to_string_lossy().into_owned(),
        None => path.to_string(),
    }
}

/// Windows's per-user application directory, `%APPDATA%` — the **roaming** one.
///
/// Roaming rather than Local because that is where yume itself keeps its own
/// (`%APPDATA%\Yume\`), and because a config file and a 碼表 are exactly the
/// kind of thing a writer expects to follow them to another machine.
#[cfg(windows)]
fn appdata_dir() -> Option<PathBuf> {
    match env::var("APPDATA") {
        Ok(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => None,
    }
}

/// The global config directory.
///
/// `$XDG_CONFIG_HOME/yumete` or `~/.config/yumete`; on Windows,
/// `%APPDATA%\yumete`. The XDG variables are honoured **first on every
/// platform**: they are how a writer says where they want their files, and a
/// Windows shell that sets them (MSYS, WSL-adjacent tooling) is saying it on
/// purpose.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = xdg("XDG_CONFIG_HOME") {
        return dir.join("yumete");
    }
    #[cfg(windows)]
    if let Some(appdata) = appdata_dir() {
        return appdata.join("yumete");
    }
    if let Some(home) = home_dir() {
        return home.join(".config").join("yumete");
    }
    homeless().join(".config").join("yumete")
}

/// **Where the config and data directories hang when there is no home**
/// (`env -i`, some containers): the filesystem's root.
///
/// Warning: **Never the working directory.** The global config names
/// programs to run and the data directory keeps which folders are trusted;
/// a relative path would read both out of whatever folder the editor was
/// started in, which is the one place they must not come from.
fn homeless() -> PathBuf {
    PathBuf::from(std::path::MAIN_SEPARATOR_STR)
}

/// An XDG base directory from the environment: set, and a whole path. The
/// XDG rules say a relative one is to be ignored, and for the reason
/// [`homeless`] gives it must be.
fn xdg(name: &str) -> Option<PathBuf> {
    let dir = PathBuf::from(env::var_os(name)?);
    dir.is_absolute().then_some(dir)
}

/// Where files that can be made again are kept: `$XDG_CACHE_HOME/yumete` or
/// `~/.cache/yumete`; on Windows, `%LOCALAPPDATA%\yumete\cache`. `None` when
/// there is no home.
pub fn cache_dir() -> Option<PathBuf> {
    if let Some(dir) = xdg("XDG_CACHE_HOME") {
        return Some(dir.join("yumete"));
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        return Some(local.join("yumete").join("cache"));
    }
    home_dir().map(|home| home.join(".cache").join("yumete"))
}

/// The user data directory.
///
/// `$XDG_DATA_HOME/yumete` or `~/.local/share/yumete`; on Windows,
/// `%APPDATA%\yumete` — the *same* directory the config is in, which is
/// deliberate. Windows has no split between「設定」and「資料」at this level,
/// and yume's own `%APPDATA%\Yume\` holds both; so `config.toml` sits at the
/// root with `data\` and `schemes\` beside it, and one directory is the whole
/// answer to「我的東西在哪」.
///
/// This is where user-added scheme tables and 碼表 live; see the development
/// plan's data-management section for the full resolution order.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = xdg("XDG_DATA_HOME") {
        return dir.join("yumete");
    }
    #[cfg(windows)]
    if let Some(appdata) = appdata_dir() {
        return appdata.join("yumete");
    }
    if let Some(home) = home_dir() {
        return home.join(".local").join("share").join("yumete");
    }
    homeless().join(".local").join("share").join("yumete")
}

/// The install-prefix data directories that ship alongside the binary.
///
/// Resolves `<prefix>/bin/yumete` to `<prefix>/share/yumete`, which is where a
/// Homebrew (or manual) install places the bundled scheme tables and fonts.
/// On Windows there is no such prefix convention — a program's data sits
/// beside its `.exe` — so the executable's **own** directory is searched too.
///
/// Warning: **Two answers, because `current_exe()` gives a different one per
/// platform** (`[^135]`'s two-formula design turns on this). Homebrew installs
/// each formula into its own `<prefix>/Cellar/<name>/<version>/` and symlinks
/// the contents into the shared `<prefix>`, so `yumete` and a separate
/// `yume-data` meet in `<prefix>/share/yumete` — and only there.
///
/// * macOS: `current_exe()` returns the path as invoked, symlink and all, so
///   `/opt/homebrew/bin/yumete` climbs to `/opt/homebrew/share/yumete`. ✓
/// * Linux: it reads `/proc/self/exe`, which is **fully resolved**, so the
///   same install climbs to `<prefix>/Cellar/yumete/0.1.0/share/yumete` — the
///   formula's own cellar, where `yume-data` never puts anything. An editor
///   that can never see the data formula.
///
/// So `$HOMEBREW_PREFIX` is used when it is set (`brew` exports it for every
/// formula's own runtime, and `brew shellenv` sets it in the user's shell),
/// and the resolved answer is kept as well — a manual `/usr/local` install has
/// no `$HOMEBREW_PREFIX` and is right either way. Both are searched, in that
/// order; [`data_search_dirs`] de-duplicates when they agree.
pub fn installed_data_dirs() -> Vec<PathBuf> {
    prefix_data_dirs(
        env::var("HOMEBREW_PREFIX").ok().as_deref(),
        env::current_exe().ok().as_deref(),
    )
}

/// [`installed_data_dirs`] with its two inputs handed in, so the platform
/// difference it exists for can be tested without setting a process-wide
/// environment variable in a threaded test runner.
fn prefix_data_dirs(brew_prefix: Option<&str>, exe: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(prefix) = brew_prefix.filter(|p| !p.is_empty()) {
        dirs.push(PathBuf::from(prefix).join("share").join("yumete"));
    }
    if let Some(prefix) = exe.and_then(Path::parent).and_then(Path::parent) {
        dirs.push(prefix.join("share").join("yumete"));
    }
    dirs
}

/// Directories named by the reader rather than found by convention.
///
/// Set once, at start-up, from `[ime] data_dirs`; read by every later call to
/// [`data_search_dirs`]. A one-shot rather than a parameter because the five
/// places that build an IME session are deliberately configuration-free — they
/// ask「資料在哪」and this is the answer, whoever set it.
static NAMED_DATA_DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Say where else to look for IME data, ahead of every convention.
///
/// Called once from start-up with `[ime] data_dirs`; later calls do nothing,
/// so the config that was loaded is the config that is in force.
pub fn set_data_dirs(dirs: Vec<PathBuf>) {
    let _ = NAMED_DATA_DIRS.set(dirs);
}

/// `$YUMETE_DATA_DIR`, split the way the platform splits a path list.
///
/// The same shape as `PATH` — `:` on Unix, `;` on Windows — so it can name
/// more than one directory, and so it reads the way every other path list on
/// the machine reads.
fn env_data_dirs() -> Vec<PathBuf> {
    match env::var_os("YUMETE_DATA_DIR") {
        Some(value) => env::split_paths(&value)
            .filter(|p| !p.as_os_str().is_empty())
            .collect(),
        None => Vec::new(),
    }
}

/// Where **yume itself** keeps the tables it compiled, if it is installed.
///
/// A machine that already types 卿雲 has already paid for that 碼表 once; it
/// should not be asked to compile it again to type in a text editor. These are
/// yume's own locations, in yume's own order — the **overlay first**, because
/// that is where a freshly recompiled table lands and the one under it is then
/// the stale copy.
///
/// **Every platform's own places, not one platform's.** macOS has its own arm,
/// not the XDG one — which is nowhere a Mac keeps anything: yume on macOS
/// installs as an **input method bundle** (`~/Library/Input Methods/Yume.app`,
/// or the same path under `/Library` when it was installed for everyone) and
/// keeps what it compiles and what the writer installed under
/// `~/Library/Application Support/Yume`. Read the XDG way, a Mac with five
/// schemes installed and working would answer 「没有裝」 to every question
/// yumete could ask, `:yume-installed` among them.
///
/// The bundle's `Contents/Resources` is handed over **as a data directory**
/// rather than as a special case: yume lays its files out there in the same
/// `data/` and `schemes/` the manifest already names, so every one of them
/// resolves by the ordinary rule.
pub fn yume_data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = env::var("YUME_DATA_DIR") {
        if !dir.is_empty() {
            dirs.push(PathBuf::from(dir));
        }
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = appdata_dir() {
            let yume = appdata.join("Yume");
            dirs.push(yume.join("data").join("compiled"));
            dirs.push(yume);
        }
        // Windows programs keep their data beside the `.exe`, and yume's
        // installer puts its tables in a `Resources\` under that.
        if let Ok(exe) = env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.join("Resources"));
                dirs.push(dir.to_path_buf());
            }
        }
    }
    // macOS, in yume's own order: what it compiled at runtime, then what the
    // writer installed, then the app bundle it shipped with — a user-level
    // install shadowing the system-wide one, the way macOS itself reads them.
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = home_dir() {
            let support = home
                .join("Library")
                .join("Application Support")
                .join("Yume");
            dirs.push(support.join("data").join("compiled"));
            dirs.push(support);
            dirs.push(mac_bundle(&home.join("Library")));
        }
        dirs.push(mac_bundle(Path::new("/Library")));
    }
    #[cfg(not(windows))]
    {
        let base = xdg("XDG_DATA_HOME")
            .or_else(|| home_dir().map(|home| home.join(".local").join("share")));
        if let Some(base) = base {
            dirs.push(base.join("yume").join("data").join("compiled"));
            dirs.push(base.join("yume"));
        }
        if let Ok(dir) = env::var("YUME_DATADIR") {
            if !dir.is_empty() {
                dirs.push(PathBuf::from(dir));
            }
        }
        // Warning: **`XDG_DATA_DIRS` has a default, and unset is not empty.** The
        // spec says `/usr/local/share:/usr/share` when it is not set, and a
        // desktop session sets it while a bare terminal, an `ssh` login and a
        // systemd user unit often do not. Reading only the variable therefore
        // made a **system-wide** 宇浩 install invisible in exactly the places a
        // writer is most likely to be — and on Linux that install is where
        // `yuman` puts `share/yume/` when it is not installing for one user.
        dirs.extend(shared_data_dirs(env::var("XDG_DATA_DIRS").ok().as_deref()));
    }
    dirs
}

/// **The Yume app's own user folder** — where it keeps the words the writer
/// taught it (`data/<tag>_user_dict.txt`) and each scheme's 調頻 and 固頂
/// (`schemes/<tag>/`). yumete reads these and never writes them.
///
/// One folder per platform, the app's: `~/Library/Application Support/Yume`,
/// `%APPDATA%\Yume`, `$XDG_DATA_HOME/yume`. `None` with no home to find it in;
/// whether it exists is the caller's question.
pub fn yume_user_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        appdata_dir().map(|appdata| appdata.join("Yume"))
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("Yume")
        })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        match xdg("XDG_DATA_HOME") {
            Some(dir) => Some(dir.join("yume")),
            None => home_dir().map(|home| home.join(".local").join("share").join("yume")),
        }
    }
}

/// The `yume/` under each of `$XDG_DATA_DIRS`, with the spec's default applied.
///
/// Handed its input rather than reading the environment, so the default can be
/// tested without setting a process-wide variable in a threaded test runner —
/// the same reason [`prefix_data_dirs`] takes its two.
#[cfg(not(windows))]
fn shared_data_dirs(list: Option<&str>) -> Vec<PathBuf> {
    let list = list
        .filter(|list| !list.trim().is_empty())
        .unwrap_or("/usr/local/share:/usr/share");
    list.split(':')
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join("yume"))
        .collect()
}

/// Where an input method bundle keeps its data, under one `Library`.
///
/// macOS installs an input method as an app in `Library/Input Methods/`, and
/// everything read-only it ships — `schemes/*.toml`, `data/*` — lives in that
/// bundle's `Contents/Resources`.
#[cfg(target_os = "macos")]
fn mac_bundle(library: &Path) -> PathBuf {
    library
        .join("Input Methods")
        .join("Yume.app")
        .join("Contents")
        .join("Resources")
}

/// The ordered list of directories to search for IME data (first found wins).
///
/// In order: the directories the reader named (`[ime] data_dirs`, then
/// `$YUMETE_DATA_DIR`), yumete's own user data dir, what shipped beside the
/// binary, and finally wherever **yume** installed its own tables.
pub fn data_search_dirs() -> Vec<PathBuf> {
    data_search_layers()
        .into_iter()
        .map(|found| found.dir)
        .collect()
}

/// Who put a search directory on the list.
///
/// The order below **is** the precedence, and it reads as「how deliberately did
/// somebody put the data there」: what the reader named beats what a convention
/// found, and what was installed *for yumete* beats another application's.
/// `:yume-where` prints the layers under these names, because a reader whose
/// data is not being picked up cannot otherwise see which of the places the
/// editor looked.
///
/// Warning: **`~/.local/share/yumete` is not one of them.** Ranked above the
/// 宇浩 input method's own directory, it would keep a reader who once copied
/// tables there on that copy for ever, while the IME's package updated
/// underneath and nothing said a word: `yuman yume update` fetches a current
/// package and 拼音 stays broken, because a year-old copy sits one layer above
/// it. The directory is yumete's own (the word list and the sessions live
/// there); it is not somewhere 碼表 are looked for. A reader who wants
/// to name a directory says so in `[ime] data_dirs`, which cannot happen by
/// dropping files anywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataSource {
    /// `[ime] data_dirs` — the reader said so in the config.
    Config,
    /// `$YUMETE_DATA_DIR` — the reader said so for this run.
    Env,
    /// `<prefix>/share/yumete` — installed beside the binary, which is where
    /// a `yume-data` formula lands.
    Prefix,
    /// Beside the `.exe` (Windows only).
    BesideExe,
    /// Where the 宇浩 input method itself keeps its data.
    Yume,
}

/// One directory the editor will look in, and why it is on the list.
#[derive(Debug, Clone)]
pub struct SearchDir {
    pub source: DataSource,
    pub dir: PathBuf,
}

/// [`data_search_dirs`], with each directory labelled by who put it there.
pub fn data_search_layers() -> Vec<SearchDir> {
    // **`$YUMETE_NO_INSTALLED_DATA`: nothing on disk, only what the binary
    // carries** — for a run whose output must not depend on the machine, such
    // as the pictures `ye --docgen` draws. The layers below include places no
    // home directory can hide (`/Library/Input Methods`, the Homebrew prefix,
    // the binary's own prefix).
    if env::var_os("YUMETE_NO_INSTALLED_DATA").is_some_and(|v| !v.is_empty()) {
        return Vec::new();
    }
    let mut found: Vec<SearchDir> = Vec::new();
    let mut add = |source: DataSource, dirs: Vec<PathBuf>| {
        found.extend(dirs.into_iter().map(|dir| SearchDir { source, dir }));
    };
    add(
        DataSource::Config,
        NAMED_DATA_DIRS.get().cloned().unwrap_or_default(),
    );
    add(DataSource::Env, env_data_dirs());
    add(DataSource::Prefix, installed_data_dirs());
    #[cfg(windows)]
    add(
        DataSource::BesideExe,
        env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .into_iter()
            .collect(),
    );
    add(DataSource::Yume, yume_data_dirs());
    // A name can be reached twice — `%APPDATA%\yumete` is both the config dir
    // and the data dir, and the `.exe`'s own directory arrives from two sides.
    // Searching it twice is only wasted syscalls, but it also makes `:yume`'s
    // account of where it looked read like a mistake.
    let mut seen = std::collections::HashSet::new();
    found.retain(|f| seen.insert(f.dir.clone()));
    found
}

/// **這個項目自己的那一份配置**，`None` ＝ 没有。
///
/// Warning: **只看這一層，不往上走**（照 helix）。helix 是
/// `find_workspace().0.join(".helix").join("config.toml")`——**先把工作區找出
/// 來，再只在那裏看**。這一支要是自己往上走，停法就和項目根那一支不一樣（停在
/// 「有 config.toml 這個**檔**」，而項目根停在「有 `.yumete` **目録**」再停在
/// `.git`），配置與項目各認各的地方。所以呼叫方把項目根遞進來。
pub fn local_config_path(root: &Path) -> Option<PathBuf> {
    let nested = root.join(".yumete").join("config.toml");
    if nested.is_file() {
        return Some(nested);
    }
    let flat = root.join(".yumete.toml");
    flat.is_file().then_some(flat)
}

// ---- Raw (as-parsed) config with per-field merge -------------------------

/// **`[editor]` settings also read under `[keys.flavor_items]`**, as the
/// setting.
const FLAVOR_ITEMS_AS_SETTINGS: &[&str] = &["heading_folds", "block_comment_lines"];

/// `[editor] tatechuyoko`, as the file spells it.
///
/// **Two shapes, one of them refused.** It is a count, and a `bool` is still
/// *parsed* so that a config holding the switch spelling loses that one line
/// rather than failing to parse at all —
/// every other setting in the file has nothing to do with this one. The old
/// value is then dropped and named; it is not read as two, because 「on」 never
/// said how many.
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum RawTatechuyoko {
    Count(usize),
    Switch(bool),
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    editor: RawEditor,
    #[serde(default)]
    theme: RawTheme,
    #[serde(default)]
    panel: RawPanel,
    #[serde(default)]
    ime: RawIme,
    #[serde(default)]
    syntax: HashMap<String, String>,
    #[serde(default)]
    keys: RawKeys,
    #[serde(default)]
    export: RawExport,
    #[serde(default)]
    ghost_text: RawGhostText,
    #[serde(default)]
    language: HashMap<String, HashMap<String, RawRunner>>,
    #[serde(default)]
    lsp: HashMap<String, RawServers>,
}

/// One language server, as it is written in the file.
#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
struct RawServer {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    /// Any table; see [`Server::config`].
    #[serde(default)]
    config: Option<serde_json::Value>,
    /// Only in `[lsp."*"]`; see [`ForEvery::except`].
    #[serde(default)]
    except: Vec<String>,
}

/// What `[lsp.<語言>]` may be: one server, or a list of candidates.
///
/// Warning: **Both spellings, on purpose.** One server is the common case and
/// `[lsp.rust] command = "rust-analyzer"` is how anybody would write it; a
/// language with no obvious answer needs the list. Forcing the list on
/// everybody would make the common case noisier for the rare one's sake.
#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum RawServers {
    One(RawServer),
    Any(Vec<RawServer>),
}

impl RawServers {
    fn into_list(self) -> Vec<RawServer> {
        match self {
            RawServers::One(server) => vec![server],
            RawServers::Any(servers) => servers,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawExport {
    vertical: Option<bool>,
    hanging: Option<bool>,
    ruby_html: Option<bool>,
    ruby_typst: Option<bool>,
    ruby_markdown: Option<bool>,
    page: Option<String>,
    vertical_latin: Option<String>,
    font_family: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawGhostText {
    on: Option<bool>,
    server: Option<String>,
    endpoint: Option<String>,
    model: Option<String>,
    pause: Option<usize>,
    infill: Option<bool>,
}

/// One command a language declares, as it is written in the file.
#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
struct RawRunner {
    run: String,
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawIme {
    scheme: Option<String>,
    start: Option<bool>,
    commit: Option<String>,
    data_dirs: Option<Vec<String>>,
    system: Option<String>,
    others: Option<String>,
    annotation: Option<String>,
    charset: Option<String>,
    charset_sort: Option<String>,
    lanes: Option<Vec<String>>,
    single_char: Option<String>,
    sentence_single_char: Option<String>,
    word_show: Option<Vec<String>>,
    learn: Option<bool>,
    /// `[ime.annotation_modes.<name>]`: a field ticked or not, by name.
    #[serde(default)]
    annotation_modes: toml::Table,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPanel {
    markers: Option<String>,
    /// Read and dropped: the panel takes the theme's colours, and a config
    /// that still writes them keeps the rest of the file rather than failing
    /// whole.
    #[allow(dead_code)]
    ink: Option<String>,
    #[allow(dead_code)]
    paper: Option<String>,
    page_size: Option<usize>,
    rounded: Option<bool>,
    display: Option<String>,
    inline_preedit: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawEditor {
    tab_width: Option<usize>,
    indent_width: Option<usize>,
    line_numbers: Option<String>,
    scrolloff: Option<usize>,
    wheel_step: Option<usize>,
    mouse: Option<bool>,
    picker_browse: Option<bool>,
    mouse_hover: Option<bool>,
    mouse_hover_text: Option<bool>,
    mouse_hover_delay: Option<usize>,
    line_number_fill: Option<bool>,
    diff_gutter: Option<bool>,
    diff_fold: Option<bool>,
    end_of_line_diagnostics: Option<String>,
    modeline: Option<bool>,
    editorconfig: Option<bool>,
    maths_preview: Option<bool>,
    maths_in_place: Option<bool>,
    preview_fit: Option<String>,
    preview_theme: Option<bool>,
    preview_vertical: Option<bool>,
    preview_font_family: Option<String>,
    yank_flash: Option<bool>,
    selection_highlight: Option<bool>,
    selection_highlight_case: Option<String>,
    selection_highlight_glyphs: Option<bool>,
    heading_folds: Option<bool>,
    block_comment_lines: Option<bool>,
    indent_guides: Option<bool>,
    indent_guides_character: Option<String>,
    indent_guides_skip_levels: Option<usize>,
    indent_guides_scope: Option<bool>,
    screenshot: Option<String>,
    indent_hint: Option<String>,
    auto_pairs: Option<String>,
    undo_steps: Option<String>,
    indent_symbol: Option<String>,
    table_rules: Option<String>,
    table_cell: Option<String>,
    table_row_lines: Option<usize>,
    language_key: Option<String>,
    show_segmentation: Option<bool>,
    word_level: Option<String>,
    word_mark: Option<String>,
    vertical_keys: Option<String>,
    /// Retired. Kept so a config that still sets it is *told*, rather than
    /// refused by the unknown-key check with no idea what to write instead.
    segmentation_threshold: Option<i64>,
    layout: Option<String>,
    zong_length: Option<usize>,
    indent: Option<usize>,
    pages_vertical: Option<usize>,
    pages_horizontal: Option<usize>,
    session: Option<bool>,
    remember: Option<bool>,
    history: Option<bool>,
    language: Option<String>,
    zong_gap: Option<usize>,
    word_completion: Option<usize>,
    completion_page_size: Option<usize>,
    signature_help_docs: Option<bool>,
    /// Read to be said: `[ime] annotation` is where this is set.
    show_chaifen: Option<toml::Value>,
    show_ruby: Option<bool>,
    ruby_dialects: Option<Vec<String>>,
    usage_groups: Option<Vec<String>>,
    tatechuyoko: Option<RawTatechuyoko>,
    code_highlight: Option<bool>,
    show_line_breaks: Option<bool>,
    hanging_punctuation: Option<bool>,
    soft_wrap: Option<bool>,
    insert_final_newline: Option<bool>,
    which_wrap: Option<String>,
    autosave: Option<bool>,
    reload_auto: Option<bool>,
    ambiguous_width: Option<String>,
    tabs: Option<String>,
    icons: Option<String>,
    syntax: Option<String>,
    rulers: Option<Vec<usize>>,
    tint_past: Option<usize>,
    measure: Option<usize>,
    centre_measure: Option<bool>,
    scrollbar: Option<bool>,
    heading_path: Option<bool>,
    hud: Option<String>,
    key_menu_delay: Option<i64>,
    scrollbar_marks: Option<Vec<String>>,
    hard_wrap: Option<usize>,
    char_info: Option<bool>,
    status_count: Option<String>,
    inactive_status: Option<String>,
    unicode_alarm: Option<bool>,
    whitespace: Option<String>,
    whitespace_space_character: Option<String>,
    whitespace_tab_character: Option<String>,
    command_line: Option<bool>,
    signature: Option<bool>,
    sidebar_buttons: Option<bool>,
    smart_case: Option<bool>,
    fuzzy_search: Option<bool>,
    margin: Option<String>,
    tab_inserts: Option<String>,
    paper_ticks: Option<usize>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawTheme {
    name: Option<String>,
    mode: Option<String>,
    ground: Option<String>,
    status_bar: Option<String>,
    /// 墨 and 紙, as `"#RRGGBB"`. Two keys per mood, and every other shade in
    /// the editor is worked out from them.
    ink: Option<String>,
    paper: Option<String>,
    ink_light: Option<String>,
    paper_light: Option<String>,
    /// 朱.
    mark: Option<String>,
    mark_light: Option<String>,
    gold: Option<String>,
    gold_light: Option<String>,
    /// 官服品色 — 紫、綠、藍, for the things that are not prose.
    purple: Option<String>,
    purple_light: Option<String>,
    green: Option<String>,
    green_light: Option<String>,
    azure: Option<String>,
    azure_light: Option<String>,
    amber: Option<String>,
    amber_light: Option<String>,
    /// 變調 — 橙、粉、青、黃綠.
    orange: Option<String>,
    orange_light: Option<String>,
    pink: Option<String>,
    pink_light: Option<String>,
    cyan: Option<String>,
    cyan_light: Option<String>,
    lime: Option<String>,
    lime_light: Option<String>,
    /// Whether a 品色 run also gets a ground (`:theme-fill`).
    fill: Option<bool>,
    /// The ink a window you are not in keeps, in percent.
    inactive: Option<u16>,
    /// The ink focus mode leaves the other paragraphs, in percent.
    focus: Option<u16>,
}

/// **The twenty-four colour keys of `[theme]`**: each key's name, where the
/// file's value is, and the colour of the theme it sets. The check and the
/// reading both go down this one list, so a key is never checked and then
/// not read, or read and never checked.
type ColourKey = (
    &'static str,
    fn(&RawTheme) -> &Option<String>,
    fn(&mut ThemeConfig) -> &mut (u8, u8, u8),
);
const COLOUR_KEYS: [ColourKey; 24] = [
    ("ink", |raw| &raw.ink, |theme| &mut theme.dark.ink),
    ("paper", |raw| &raw.paper, |theme| &mut theme.dark.paper),
    (
        "ink_light",
        |raw| &raw.ink_light,
        |theme| &mut theme.light.ink,
    ),
    (
        "paper_light",
        |raw| &raw.paper_light,
        |theme| &mut theme.light.paper,
    ),
    ("mark", |raw| &raw.mark, |theme| &mut theme.mark_dark),
    (
        "mark_light",
        |raw| &raw.mark_light,
        |theme| &mut theme.mark_light,
    ),
    ("gold", |raw| &raw.gold, |theme| &mut theme.gold_dark),
    (
        "gold_light",
        |raw| &raw.gold_light,
        |theme| &mut theme.gold_light,
    ),
    ("purple", |raw| &raw.purple, |theme| &mut theme.purple_dark),
    (
        "purple_light",
        |raw| &raw.purple_light,
        |theme| &mut theme.purple_light,
    ),
    ("green", |raw| &raw.green, |theme| &mut theme.green_dark),
    (
        "green_light",
        |raw| &raw.green_light,
        |theme| &mut theme.green_light,
    ),
    ("azure", |raw| &raw.azure, |theme| &mut theme.azure_dark),
    (
        "azure_light",
        |raw| &raw.azure_light,
        |theme| &mut theme.azure_light,
    ),
    ("amber", |raw| &raw.amber, |theme| &mut theme.amber_dark),
    (
        "amber_light",
        |raw| &raw.amber_light,
        |theme| &mut theme.amber_light,
    ),
    ("orange", |raw| &raw.orange, |theme| &mut theme.orange_dark),
    (
        "orange_light",
        |raw| &raw.orange_light,
        |theme| &mut theme.orange_light,
    ),
    ("pink", |raw| &raw.pink, |theme| &mut theme.pink_dark),
    (
        "pink_light",
        |raw| &raw.pink_light,
        |theme| &mut theme.pink_light,
    ),
    ("cyan", |raw| &raw.cyan, |theme| &mut theme.cyan_dark),
    (
        "cyan_light",
        |raw| &raw.cyan_light,
        |theme| &mut theme.cyan_light,
    ),
    ("lime", |raw| &raw.lime, |theme| &mut theme.lime_dark),
    (
        "lime_light",
        |raw| &raw.lime_light,
        |theme| &mut theme.lime_light,
    ),
];

/// `[keys]`: a table per mode, each read line by line (step 5 of the
/// keymap plan), so one bad line or one unknown mode is skipped and said,
/// never the whole file.
#[derive(Deserialize, Default)]
struct RawKeys {
    #[serde(default)]
    normal: toml::Table,
    #[serde(default)]
    select: toml::Table,
    #[serde(default)]
    insert: toml::Table,
    #[serde(default)]
    table: toml::Table,
    #[serde(default)]
    prompt: toml::Table,
    #[serde(default)]
    picker: toml::Table,
    #[serde(default)]
    picker_list: toml::Table,
    #[serde(default)]
    sidebar: toml::Table,
    #[serde(default)]
    field: toml::Table,
    #[serde(default)]
    preview: toml::Table,
    /// `[keys.helix.*]` and `[keys.vim.*]`: one keymap's own lines.
    #[serde(default)]
    helix: RawKeymapKeys,
    #[serde(default)]
    vim: RawKeymapKeys,
    /// Read as values, not as a string and a switch, so a wrong type is one
    /// line said rather than the whole file refused, as `flavor` is.
    preset: Option<toml::Value>,
    /// A level word. Read as a value, not a string, so a switch written for
    /// it (`flavor = true`) is said rather than failing the whole `[keys]`
    /// table.
    flavor: Option<toml::Value>,
    /// `[keys.flavor_items]`: one item on or off apart from the level.
    #[serde(default)]
    flavor_items: toml::Table,
    inherit: Option<toml::Value>,
    /// What else is under `[keys]`: a mode that does not exist
    /// (`[keys.visual]`), kept to be said.
    #[serde(flatten)]
    strays: toml::Table,
}

/// `[keys.helix]` or `[keys.vim]`: the modes a keymap's own lines may be for.
#[derive(Deserialize, Default)]
struct RawKeymapKeys {
    #[serde(default)]
    normal: toml::Table,
    #[serde(default)]
    select: toml::Table,
    #[serde(default)]
    insert: toml::Table,
    /// Any other mode, kept to be said.
    #[serde(flatten)]
    strays: toml::Table,
}

impl RawKeymapKeys {
    fn is_empty(&self) -> bool {
        self.normal.is_empty()
            && self.select.is_empty()
            && self.insert.is_empty()
            && self.strays.is_empty()
    }
}

/// **One layer of a Raw section over another, the later one winning field by
/// field.**
///
/// `overlay!(into, from, RawX { a, b; c, d })` takes `from` apart into the
/// fields named, and each one before the `;` that the later layer wrote
/// replaces `into`'s. Those after the `;` are only taken out, for the caller to
/// merge in its own way. The pattern has no `..`, so a field added to the
/// section and named nowhere here does not compile: none can be forgotten.
macro_rules! overlay {
    ($into:expr, $from:expr, $raw:ident { $($field:ident),* $(,)? $(; $($own:ident),* $(,)?)? }) => {
        let $raw { $($field,)* $($($own,)*)? } = $from;
        $(
            if $field.is_some() {
                $into.$field = $field;
            }
        )*
    };
}

/// **`out.<field> = <value>` for each field the file wrote**, as it was
/// written: the settings that need no checking and no clamping, whose name is
/// the same in the Raw section and in the config it is read into.
macro_rules! take {
    ($raw:ident => $out:ident; $($field:ident),* $(,)?) => {
        $(
            if let Some(value) = $raw.$field {
                $out.$field = value;
            }
        )*
    };
}

impl RawConfig {
    /// Overlay `other` onto `self`, field by field (later wins; keymaps extend).
    fn merge(&mut self, other: RawConfig) {
        let RawConfig {
            editor,
            theme,
            panel,
            ime,
            syntax: by_name,
            keys,
            export,
            ghost_text,
            language: runners,
            lsp: servers,
        } = other;
        overlay!(
            self.editor,
            editor,
            RawEditor {
                tab_width,
                indent_width,
                line_numbers,
                scrolloff,
                wheel_step,
                mouse,
                picker_browse,
                mouse_hover,
                mouse_hover_text,
                mouse_hover_delay,
                line_number_fill,
                diff_gutter,
                diff_fold,
                end_of_line_diagnostics,
                modeline,
                editorconfig,
                maths_preview,
                maths_in_place,
                preview_fit,
                preview_theme,
                preview_vertical,
                preview_font_family,
                yank_flash,
                selection_highlight,
                selection_highlight_case,
                selection_highlight_glyphs,
                heading_folds,
                block_comment_lines,
                indent_guides,
                indent_guides_character,
                indent_guides_skip_levels,
                indent_guides_scope,
                screenshot,
                indent_hint,
                auto_pairs,
                undo_steps,
                indent_symbol,
                table_rules,
                table_cell,
                table_row_lines,
                language_key,
                show_segmentation,
                word_level,
                word_mark,
                vertical_keys,
                segmentation_threshold,
                layout,
                zong_length,
                indent,
                pages_vertical,
                pages_horizontal,
                session,
                remember,
                history,
                language,
                zong_gap,
                word_completion,
                completion_page_size,
                signature_help_docs,
                show_chaifen,
                show_ruby,
                ruby_dialects,
                usage_groups,
                tatechuyoko,
                code_highlight,
                show_line_breaks,
                hanging_punctuation,
                soft_wrap,
                insert_final_newline,
                which_wrap,
                autosave,
                reload_auto,
                ambiguous_width,
                tabs,
                icons,
                syntax,
                rulers,
                tint_past,
                measure,
                centre_measure,
                scrollbar,
                heading_path,
                hud,
                key_menu_delay,
                scrollbar_marks,
                hard_wrap,
                char_info,
                status_count,
                inactive_status,
                unicode_alarm,
                whitespace,
                whitespace_space_character,
                whitespace_tab_character,
                command_line,
                signature,
                sidebar_buttons,
                smart_case,
                fuzzy_search,
                margin,
                tab_inserts,
                paper_ticks,
            }
        );
        overlay!(self.ime, ime, RawIme {
            scheme, start, commit, data_dirs, system, others, annotation, charset, charset_sort, lanes,
            single_char, sentence_single_char, word_show, learn;
            annotation_modes
        });
        // Field by field, as `[keys.flavor_items]`: a project can tick one
        // field of a mode without restating the rest.
        for (name, ticks) in annotation_modes {
            match (self.ime.annotation_modes.get_mut(&name), ticks.as_table()) {
                (Some(toml::Value::Table(mine)), Some(theirs)) => {
                    mine.extend(theirs.clone());
                }
                _ => {
                    self.ime.annotation_modes.insert(name, ticks);
                }
            }
        }
        // Merged entry by entry, so a project can add to what the global config
        // says rather than having to restate it.
        self.syntax.extend(by_name);
        // Warning: **Entry by entry here too, `language` and `lsp` included**:
        // otherwise a project's `[language.…]` and `[lsp.…]` are read, checked,
        // and then dropped on the floor by this merge, so a project could only
        // ever restate the global config — which is exactly what the comment
        // above says it should not have to do.
        for (name, verbs) in runners {
            self.language.entry(name).or_default().extend(verbs);
        }
        self.lsp.extend(servers);
        // `ink` and `paper` are read and dropped: the panel takes the theme's
        // colours.
        overlay!(self.panel, panel, RawPanel {
            markers, page_size, rounded, display, inline_preedit;
            ink, paper
        });
        let _ = (ink, paper);
        overlay!(
            self.export,
            export,
            RawExport {
                vertical,
                hanging,
                ruby_html,
                ruby_typst,
                ruby_markdown,
                page,
                vertical_latin,
                font_family,
            }
        );
        overlay!(
            self.ghost_text,
            ghost_text,
            RawGhostText {
                on,
                server,
                endpoint,
                model,
                pause,
                infill,
            }
        );
        overlay!(
            self.theme,
            theme,
            RawTheme {
                name,
                mode,
                ground,
                status_bar,
                ink,
                paper,
                ink_light,
                paper_light,
                mark,
                mark_light,
                gold,
                gold_light,
                purple,
                purple_light,
                green,
                green_light,
                azure,
                azure_light,
                amber,
                amber_light,
                orange,
                orange_light,
                pink,
                pink_light,
                cyan,
                cyan_light,
                lime,
                lime_light,
                fill,
                inactive,
                focus,
            }
        );
        overlay!(self.keys, keys, RawKeys {
            preset, flavor, inherit;
            normal, select, insert, table, prompt, picker, picker_list, sidebar, field, preview, helix, vim,
            flavor_items, strays
        });
        // Deep, as helix merges: a project's `[keys.normal.space]` adds to
        // the global one's rather than replacing it.
        merge_key_tables(&mut self.keys.normal, normal);
        merge_key_tables(&mut self.keys.select, select);
        merge_key_tables(&mut self.keys.insert, insert);
        merge_key_tables(&mut self.keys.table, table);
        merge_key_tables(&mut self.keys.prompt, prompt);
        merge_key_tables(&mut self.keys.picker, picker);
        merge_key_tables(&mut self.keys.picker_list, picker_list);
        merge_key_tables(&mut self.keys.sidebar, sidebar);
        merge_key_tables(&mut self.keys.field, field);
        merge_key_tables(&mut self.keys.preview, preview);
        for (mine, theirs) in [(&mut self.keys.helix, helix), (&mut self.keys.vim, vim)] {
            let RawKeymapKeys {
                normal,
                select,
                insert,
                strays,
            } = theirs;
            merge_key_tables(&mut mine.normal, normal);
            merge_key_tables(&mut mine.select, select);
            merge_key_tables(&mut mine.insert, insert);
            mine.strays.extend(strays);
        }
        self.keys.strays.extend(strays);
        self.keys.flavor_items.extend(flavor_items);
    }

    fn into_config(self) -> Config {
        self.into_config_saying(&mut Vec::new())
    }

    /// **鉗掉了就說一聲**。
    ///
    /// 一個超出範圍的數不許**靜靜**換掉：檔裏寫着 `zong_length = 999`，編輯器用
    /// 64，設置面板上顯示的也是 64——文件說的和編輯器做的不是一回事，就得有一處
    /// 說出來。拼錯的鍵、拼錯的詞都會出聲；這是同一件事的另一半。
    ///
    /// Warning: **`into_config()` 那一支把話丟掉**。它是兩個測試助手的入口
    /// （`from_toml`／`from_sources`），那裏没有人收；真正讀檔的那條路走這一支。
    fn into_config_saying(self, problems: &mut Vec<String>) -> Config {
        let RawConfig {
            editor,
            theme,
            panel,
            ime,
            syntax,
            keys,
            export,
            ghost_text,
            language,
            lsp,
        } = self;
        let mut config = Config::default();
        // Section by section, in the order their problems are said.
        //
        // A setting written under `[keys.flavor_items]` is read as the
        // setting, and `[editor]`, read after it, says otherwise.
        flavor_items_as_settings(&keys.flavor_items, &mut config.editor);
        editor_into(editor, &mut config.editor, problems);
        languages_into(
            language,
            lsp,
            &mut config.language,
            &mut config.lsp,
            &mut config.every_language,
        );
        ime_into(ime, &mut config.ime);
        config.syntax.by_name = syntax;
        theme_into(theme, &mut config.theme, problems);
        panel_into(panel, &mut config.panel, problems);
        export_into(export, &mut config.export, problems);
        ghost_text_into(ghost_text, &mut config.ghost_text, problems);
        keys_into(keys, &mut config.keys, problems);
        config
    }
}

/// `want` 鉗進 `low..=high`，鉗動了就記一條。`range` 是給人看的那半句。
fn held(problems: &mut Vec<String>, at: &str, want: usize, got: usize, range: &str) -> usize {
    if got != want {
        problems.push(said(
            format!("{at}：输入的 {want} 不在合法范围 {range}"),
            format!("{at}：輸入的 {want} 不在合法範圍 {range}"),
            format!("{at}: {want} is outside {range}"),
        ));
    }
    got
}

/// **按那一項自己聲明的域鉗，而不是在這裏另寫一遍**。
///
/// 域寫在 `settings_ui::SETTINGS` 的 `Kind::Count` 上，面板照它畫、照它
/// 停。這一支另手寫一遍就會分岔：`indent_width` 這裏只有 `.max(1)` 而
/// 面板寫着 1–16 的話，配置檔裏 `999` 靜靜收下，一下 `>` 把正文推到第 1008 欄
/// 推出屏幕——而同一個 `999` 從 `:indent-width` 打進去是拒的。
/// `tests/suite/settings_ui.rs::every_count_the_panel_declares_is_held_coming_in`
/// 盯着「每一行聲明的上界都真的攔得住」。
fn as_declared(
    problems: &mut Vec<String>,
    table: &str,
    key: &str,
    want: usize,
    fallback: usize,
) -> usize {
    let Some((low, high, zeroed)) = crate::settings_ui::counted(table, key) else {
        return fallback;
    };
    let got = match zeroed && want == 0 {
        true => 0,
        false => want.clamp(low, high),
    };
    let range = match zeroed && low > 0 {
        true => zero_or(low, high),
        false => span(low, high),
    };
    held(problems, &format!("[{table}] {key}"), want, got, &range)
}

/// **Each column held to the range the setting declares**, the way
/// [`as_declared`] holds a number: one outside it is left out and
/// said, rather than pulled in to a stripe nobody asked for. In
/// order, each once.
fn rulers_held(problems: &mut Vec<String>, want: Vec<usize>) -> Vec<usize> {
    let (low, high) = crate::settings_ui::columns("editor", "rulers").unwrap_or((1, 400));
    let mut kept = Vec::new();
    for column in want {
        match (low..=high).contains(&column) {
            true => kept.push(column),
            false => problems.push(said(
                format!(
                    "[editor] rulers：输入的 {column} 不在合法范围 {}",
                    span(low, high)
                ),
                format!(
                    "[editor] rulers：輸入的 {column} 不在合法範圍 {}",
                    span(low, high)
                ),
                format!("[editor] rulers: {column} is outside {}", span(low, high)),
            )),
        }
    }
    kept.sort_unstable();
    kept.dedup();
    kept
}

/// **`[editor]` into `out`**, each value clamped or refused as the setting
/// declares, and each one that is said in `problems`.
fn editor_into(raw: RawEditor, out: &mut EditorConfig, problems: &mut Vec<String>) {
    take!(raw => out;
        mouse, picker_browse, mouse_hover, mouse_hover_text, table_rules, table_cell, line_number_fill,
        diff_gutter, diff_fold, modeline, editorconfig, yank_flash, selection_highlight, selection_highlight_glyphs,
        heading_folds, block_comment_lines, indent_guides, indent_guides_scope, maths_preview,
        maths_in_place, preview_fit, preview_theme, preview_vertical, screenshot, indent_hint,
        auto_pairs, undo_steps, session, remember, history, signature_help_docs, show_ruby,
        usage_groups, code_highlight, show_line_breaks, hanging_punctuation, soft_wrap,
        insert_final_newline, reload_auto, autosave, centre_measure, scrollbar, heading_path, hud,
        char_info,
        inactive_status, status_count, unicode_alarm, signature, sidebar_buttons, command_line,
        fuzzy_search, smart_case, syntax, language,
    );
    if let Some(width) = raw.indent_width {
        out.indent_width = as_declared(problems, "editor", "indent_width", width, width.max(1));
    }
    if let Some(tab) = raw.tab_width {
        out.tab_width = as_declared(problems, "editor", "tab_width", tab, tab.max(1));
    }
    if let Some(mode) = raw.line_numbers {
        out.line_numbers = parse_line_numbers(&mode);
    }
    if let Some(off) = raw.scrolloff {
        out.scrolloff = as_declared(problems, "editor", "scrolloff", off, off);
    }
    // Zero is 「the terminal's own step」, which is one notch, one unit —
    // not 「do not scroll」, which is a setting nobody wants and which a
    // stuck mouse would be indistinguishable from.
    if let Some(step) = raw.wheel_step {
        out.wheel_step = as_declared(problems, "editor", "wheel_step", step, step.max(1));
    }
    if let Some(wait) = raw.mouse_hover_delay {
        out.mouse_hover_delay = as_declared(problems, "editor", "mouse_hover_delay", wait, wait);
    }
    if let Some(lines) = raw.table_row_lines {
        out.table_row_lines = as_declared(problems, "editor", "table_row_lines", lines, lines);
    }
    if let Some(key) = raw.language_key {
        match LanguageKey::parse(&key) {
            Some(_) => out.language_key = key,
            None => problems.push(said(
                format!(
                    "[editor] language_key：不认得「{key}」——只能是 off、F1 到 F12、\
                     C-<字母> 或 A-<字母>"
                ),
                format!(
                    "[editor] language_key：不認得「{key}」——只能是 off、F1 到 F12、\
                     C-<字母> 或 A-<字母>"
                ),
                format!("[editor] language_key: \"{key}\" is not a key; only off, F1 to F12, C-<letter> or A-<letter>"),
            )),
        }
    }
    if let Some(word) = raw
        .end_of_line_diagnostics
        .as_deref()
        .and_then(eol_diagnostics_word)
    {
        out.end_of_line_diagnostics = word.to_string();
    }
    if let Some(word) = raw.selection_highlight_case.as_deref() {
        if SELECTION_HIGHLIGHT_CASE_WORDS.contains(&word) {
            out.selection_highlight_case = word.to_string();
        }
    }
    // **One character, one cell wide** (an empty guide and `ab` are not
    // taken): anything else keeps the factory's.
    if let Some(character) = raw.indent_guides_character {
        match one_character(&character, true) {
            true => out.indent_guides_character = character,
            false => problems.push(said(
                format!("[editor] indent_guides_character = \"{character}\"：只能是一个半角字符"),
                format!("[editor] indent_guides_character = \"{character}\"：只能是一個半角字符"),
                format!("[editor] indent_guides_character = \"{character}\": one character, one cell wide"),
            )),
        }
    }
    if let Some(skip) = raw.indent_guides_skip_levels {
        out.indent_guides_skip_levels = held(
            problems,
            "[editor] indent_guides_skip_levels",
            skip,
            skip.min(8),
            &span(0, 8),
        );
    }
    // Unlike `[export] font_family`, an empty list is a value here: it
    // says "the export's", and a layer above may say it over one below.
    if let Some(fonts) = raw.preview_font_family {
        out.preview_font_family = fonts.trim().to_string();
    }
    // One character, as the guide, wide or narrow: it
    // stands in a paragraph's opening square.
    if let Some(symbol) = raw.indent_symbol {
        match one_character(&symbol, false) {
            true => out.indent_symbol = symbol,
            false => problems.push(said(
                format!("[editor] indent_symbol = \"{symbol}\"：只能是一个字符"),
                format!("[editor] indent_symbol = \"{symbol}\"：只能是一個字符"),
                format!("[editor] indent_symbol = \"{symbol}\": one character"),
            )),
        }
    }
    if let Some(level) = raw
        .word_level
        .as_deref()
        .and_then(yumete_cjk::WordLevel::parse)
    {
        out.word_level = level;
    }
    // `off` is one of the ways; naming a way turns it on.
    match raw.word_mark.as_deref() {
        Some("off") => out.show_segmentation = false,
        Some(word) => {
            if let Some(mark) = yumete_cjk::WordMark::parse(word) {
                out.word_mark = mark;
                out.show_segmentation = true;
            }
        }
        None => {}
    }
    if let Some(way) = raw
        .vertical_keys
        .as_deref()
        .and_then(yumete_cjk::VerticalKeys::parse)
    {
        out.vertical_keys = way;
    }
    if let Some(layout) = raw.layout {
        // An unrecognised value keeps the default rather than refusing to
        // start, like every other setting here.
        if let Some(parsed) = Layout::parse(&layout) {
            out.layout = parsed;
        }
    }
    if let Some(n) = raw.indent {
        // Two is the Chinese convention and eight is more than anyone
        // means; a number outside that is a typo, not a preference.
        out.indent = held(problems, "[editor] indent", n, n.min(8), &span(0, 8));
    }
    if let Some(n) = raw.pages_vertical {
        out.pages_vertical = held(
            problems,
            "[editor] pages_vertical",
            n,
            n.clamp(1, 4),
            &span(1, 4),
        );
    }
    if let Some(n) = raw.pages_horizontal {
        out.pages_horizontal = held(
            problems,
            "[editor] pages_horizontal",
            n,
            n.clamp(1, 4),
            &span(1, 4),
        );
    }
    if let Some(length) = raw.zong_length {
        // Below ~4 a 縱 stops being a column of text; above 64 no terminal
        // is tall enough and the eye loses the sweep anyway.
        // `0` is not a length, it is "as long as the window allows", so it
        // passes through rather than being clamped up to four.
        // **下界 8，和 `:view-wrap-height` 同一個數**（`MIN_WRAP_WIDTH`）——同一個
        // 設置不許有兩個下界。8 是安全線不是口味：比它窄，一個全角字會被擠到自己那一行上，没完没了。
        let kept = if length == 0 { 0 } else { length.clamp(8, 64) };
        out.zong_length = held(
            problems,
            "[editor] zong_length",
            length,
            kept,
            &zero_or(8, 64),
        );
    }
    if let Some(n) = raw.word_completion {
        out.word_completion = held(
            problems,
            "[editor] word_completion",
            n,
            n.min(20),
            &span(0, 20),
        );
    }
    if let Some(n) = raw.completion_page_size {
        out.completion_page_size = held(
            problems,
            "[editor] completion_page_size",
            n,
            n.clamp(1, 20),
            &span(1, 20),
        );
    }
    if let Some(gap) = raw.zong_gap {
        out.zong_gap = held(problems, "[editor] zong_gap", gap, gap.min(4), &span(0, 4));
    }
    if let Some(RawTatechuyoko::Count(at_most)) = raw.tatechuyoko {
        let kept = match at_most >= TATECHUYOKO_CLASSIC {
            true => at_most.min(TATECHUYOKO_MAX),
            false => 0,
        };
        // `0` 本來就是「不用」，所以只有真的寫了一個數纔算鉗動。
        out.tatechuyoko = match at_most {
            0 => kept,
            _ => held(
                problems,
                "[editor] tatechuyoko",
                at_most,
                kept,
                &zero_or(TATECHUYOKO_CLASSIC, TATECHUYOKO_MAX),
            ),
        };
    }
    // **`whichwrap`，照 vim 的拼法。** 逗號和空格隨便加（`"<,>,b,h,l"` 和
    // `"<>bhl"` 一樣），重複的字母只記一次。
    //
    // Warning: **只查人寫出來的那一份。** 出廠值不過這道閘——不然每個人開機都
    // 要挨一句抱怨，而出廠值是我們自己寫的。
    if let Some(written) = raw.which_wrap.as_deref() {
        let (kept, bad) = yumete_cjk::read_which_wrap(written);
        if bad.contains(&'s') {
            problems.push(said(
                format!("[editor] which_wrap = \"{written}\"：s 不是合法字母。空格在yumete中是菜单键"),
                format!("[editor] which_wrap = \"{written}\"：s 不是合法字母。空格在yumete中是菜單鍵"),
                format!("[editor] which_wrap = \"{written}\": s is not allowed; Space is the menu key in yumete"),
            ));
        }
        if bad.iter().any(|c| *c != 's') {
            problems.push(said(
                format!(
                    "[editor] which_wrap = \"{written}\"：出现了不合法字母。只允许 b h l < > ~"
                ),
                format!(
                    "[editor] which_wrap = \"{written}\"：出現了不合法字母。只允許 b h l < > ~"
                ),
                format!("[editor] which_wrap = \"{written}\": only the letters b h l < > ~"),
            ));
        }
        out.which_wrap = kept;
    }
    if let Some(columns) = raw.rulers {
        out.rulers = rulers_held(problems, columns);
    }
    if let Some(column) = raw.tint_past {
        out.tint_past = held(
            problems,
            "[editor] tint_past",
            column,
            column.min(400),
            &span(0, 400),
        );
    }
    if let Some(measure) = raw.measure {
        out.measure = held(
            problems,
            "[editor] measure",
            measure,
            measure.min(400),
            &span(0, 400),
        );
    }
    // Below zero is one value, never, however it is written; the rest is
    // held to the range the row declares, as any count is.
    if let Some(wait) = raw.key_menu_delay {
        out.key_menu_delay = match usize::try_from(wait) {
            Ok(ms) => as_declared(problems, "editor", "key_menu_delay", ms, ms) as i64,
            Err(_) => -1,
        };
    }
    if let Some(words) = raw.scrollbar_marks {
        out.scrollbar_marks = words
            .into_iter()
            .filter(|w| SCROLLBAR_MARK_WORDS.contains(&w.as_str()))
            .collect();
    }
    if let Some(width) = raw.hard_wrap {
        out.hard_wrap = held(
            problems,
            "[editor] hard_wrap",
            width,
            width.min(400),
            &span(0, 400),
        );
    }
    if let Some(word) = raw.whitespace.as_deref() {
        if WHITESPACE_WORDS.contains(&word) {
            out.whitespace = word.to_string();
        }
    }
    // **One character, one cell wide**, as the indent guide's: anything
    // else keeps the factory's.
    for (key, written, kept) in [
        (
            "whitespace_space_character",
            raw.whitespace_space_character,
            &mut out.whitespace_space_character,
        ),
        (
            "whitespace_tab_character",
            raw.whitespace_tab_character,
            &mut out.whitespace_tab_character,
        ),
    ] {
        let Some(character) = written else { continue };
        match one_character(&character, true) {
            true => *kept = character,
            false => problems.push(said(
                format!("[editor] {key} = \"{character}\"：只能是一个半角字符"),
                format!("[editor] {key} = \"{character}\"：只能是一個半角字符"),
                format!("[editor] {key} = \"{character}\": one character, one cell wide"),
            )),
        }
    }
    if let Some(word) = raw.margin.as_deref().and_then(Margin::parse) {
        out.margin = word;
    }
    match raw.tab_inserts.as_deref() {
        Some("spaces") => out.tab_spaces = true,
        Some("tab") => out.tab_spaces = false,
        _ => {}
    }
    if let Some(ticks) = raw.paper_ticks {
        out.paper_ticks = held(
            problems,
            "[editor] paper_ticks",
            ticks,
            ticks.min(64),
            &span(0, 64),
        );
    }
    if let Some(tabs) = raw.tabs {
        if let Some(parsed) = Tabs::parse(&tabs) {
            out.tabs = parsed;
        }
    }
    if let Some(icons) = raw.icons {
        if let Some(parsed) = Icons::parse(&icons) {
            out.icons = parsed;
        }
    }
    if let Some(width) = raw.ambiguous_width {
        // An unknown value keeps the default rather than picking one: a
        // typo here shifts every line on the page.
        if let Some(parsed) = Ambiguity::parse(&width) {
            out.ambiguous_width = parsed;
        }
    }
}

/// **`[language.*]` and `[lsp.*]` into `runners` and `servers`.**
fn languages_into(
    raw_runners: HashMap<String, HashMap<String, RawRunner>>,
    raw_servers: HashMap<String, RawServers>,
    runners: &mut HashMap<String, HashMap<String, Runner>>,
    servers: &mut HashMap<String, Vec<Server>>,
    every: &mut Vec<ForEvery>,
) {
    // **What each language can be told to run**: the ones that come filled
    // in, then the file's, verb by verb. A command that will not do what it
    // says is a config error, said with the file, rather than a program that
    // runs and does something else — see [`Runner`].
    //
    // Warning: **An empty `run` takes the verb away**, as `command = ""` turns
    // a server off: otherwise a filled-in command could not be refused.
    *runners = factory_runners();
    for (language, verbs) in raw_runners {
        let here = runners.entry(language).or_default();
        for (verb, raw) in verbs {
            if raw.run.trim().is_empty() {
                here.remove(&verb);
                continue;
            }
            let Some(kind) = RunKind::parse(raw.kind.as_deref().unwrap_or("")) else {
                continue;
            };
            let runner = Runner { run: raw.run, kind };
            if runner.fault().is_some() {
                continue;
            }
            here.insert(verb, runner);
        }
    }
    runners.retain(|_, verbs| !verbs.is_empty());
    // **The two that come filled in, then whatever the file says.** A
    // named language replaces the built-in one outright rather than
    // merging into it: half of somebody else's command line and half of
    // yours is not a command anybody wrote.
    *servers = factory_servers();
    every.clear();
    for (language, raw) in raw_servers {
        let named = raw.into_list().into_iter().map(|one| {
            let server = Server {
                command: one.command,
                args: one.args,
                config: one.config,
            };
            (server, one.except)
        });
        if language == EVERY_LANGUAGE {
            every.extend(named.map(|(server, except)| ForEvery { server, except }));
            continue;
        }
        servers.insert(language, named.map(|(server, _)| server).collect());
    }
}

/// **`[ime]` into `out`.** A word that is none of yume's keeps the default;
/// `complain_about` is where it is said.
fn ime_into(raw: RawIme, out: &mut ImeConfig) {
    take!(raw => out; scheme, learn, start);
    if let Some(commit) = raw.commit {
        // Whatever comes out here is one of yume's three tags, so nothing
        // downstream has to know that 自動 is a second name for 唯一 — or
        // that a word may be neither.
        out.commit = commit_tag(&commit).map(String::from);
    }
    if let Some(dirs) = raw.data_dirs {
        out.data_dirs = dirs
            .iter()
            .map(|d| PathBuf::from(expand_tilde(d)))
            .collect();
    }
    if let Some(system) = raw.system {
        out.system = SystemImePolicy::from_config(&system);
    }
    if let Some(others) = raw.others {
        out.others = OtherImePolicy::from_config(&others);
    }
    // A word that is not one of yume's keeps the default, as a mode name
    // nobody declared does below.
    if let Some(word) = raw.charset.filter(|w| CHARSET_WORDS.contains(&w.as_str())) {
        out.charset = word;
    }
    if let Some(word) = raw
        .charset_sort
        .filter(|w| CHARSET_SORT_WORDS.contains(&w.as_str()))
    {
        out.charset_sort = word;
    }
    if let Some(lanes) = raw.lanes {
        out.lanes = lanes
            .into_iter()
            .filter(|l| LANE_WORDS.contains(&l.as_str()))
            .collect();
    }
    if let Some(word) = raw
        .single_char
        .filter(|w| SINGLE_CHAR_WORDS.contains(&w.as_str()))
    {
        out.single_char = word;
    }
    if let Some(word) = raw
        .sentence_single_char
        .filter(|w| SINGLE_CHAR_WORDS.contains(&w.as_str()))
    {
        out.sentence_single_char = word;
    }
    if let Some(words) = raw.word_show {
        out.word_show = words
            .into_iter()
            .filter(|w| WORD_SHOW_WORDS.contains(&w.as_str()))
            .collect();
    }
    out.annotation_modes = annotation_modes_from(&raw.annotation_modes);
    if let Some(word) = raw.annotation {
        if annotation_words(&out.annotation_modes).contains(&word) {
            out.annotation = word;
        }
    }
}

/// **`[theme]` into `out`**: the named theme first, then every key that says
/// otherwise about one of its colours.
fn theme_into(raw: RawTheme, out: &mut ThemeConfig, problems: &mut Vec<String>) {
    if let Some(name) = &raw.name {
        if !name.trim().is_empty() {
            // The name picks the whole set of anchors, and the keys below
            // then override whichever of them the reader has an opinion
            // about — so `name = "黑白"` plus `mark = "#…"` is a sentence.
            //
            // **A name that is no theme changes nothing, label included**:
            // keeping the default colours under the unknown name would draw
            // 墨香 for a config naming a retired theme such as `complement`
            // while `:theme` and the panel called it `complement`. The
            // config check says the name is not a theme's.
            if let Some(mut named) = ThemeConfig::named(name) {
                named.mode = out.mode;
                named.ground = out.ground;
                *out = named;
            }
        }
    }
    if let Some(mode) = raw.mode.as_deref().and_then(Mode::parse) {
        out.mode = mode;
    }
    if let Some(ground) = raw.ground.as_deref().and_then(Ground::parse) {
        out.ground = ground;
    }
    if let Some(bar) = raw.status_bar.as_deref().and_then(StatusBar::parse) {
        out.status_bar = bar;
    }
    for (_, written, slot) in COLOUR_KEYS {
        if let Some(rgb) = written(&raw).as_deref().and_then(parse_hex) {
            *slot(out) = rgb;
        }
    }
    take!(raw => out; fill);
    if let Some(inactive) = raw.inactive {
        out.inactive = as_declared(problems, "theme", "inactive", inactive.into(), 100) as u16;
    }
    if let Some(focus) = raw.focus {
        out.focus = as_declared(problems, "theme", "focus", focus.into(), 50) as u16;
    }
}

/// **`[panel]` into `out`.**
fn panel_into(raw: RawPanel, out: &mut PanelConfig, problems: &mut Vec<String>) {
    take!(raw => out; rounded);
    if let Some(markers) = raw.markers {
        // An empty list would leave every candidate unnumbered; keep the
        // default rather than silently taking the numbers away.
        //
        // **半角的序號對不齊**：手冊寫着「每一個都要全角」，只問空不空的話
        // `markers = "ABCDEFGHI"` 靜靜收下，候選欄的格子一欄一欄地錯開。
        //
        // Warning: **問的是 ASCII，不是量出來的寬度。** `①②③` 是 East Asian
        // Ambiguous：CJK 字體裏兩格，別處一格，而 [`yumete_cjk::char_width`]
        // 答的是**此刻那個全局**怎麼設的——拿它當閘，同一個配置檔在兩臺終端
        // 上一個收一個拒。能數得清的只有「這個字在哪裏都是窄的」。
        let narrow: String = markers.chars().filter(char::is_ascii).collect();
        if markers.is_empty() {
        } else if !narrow.is_empty() {
            // 一個都不全角的時候不必把同一串字說兩遍。
            let (which_s, which) = match narrow == markers {
                true => (format!("「{markers}」"), format!("「{markers}」")),
                false => (
                    format!("「{markers}」里的「{narrow}」"),
                    format!("「{markers}」裏的「{narrow}」"),
                ),
            };
            let which_en = match narrow == markers {
                true => format!("\"{markers}\" is"),
                false => format!("\"{narrow}\" in \"{markers}\" are"),
            };
            problems.push(said(
                format!(
                    "[panel] markers：{which_s}不是全角的——序号要全角，\
                     不然候选栏的格子对不齐"
                ),
                format!(
                    "[panel] markers：{which}不是全角的——序號要全角，\
                     不然候選欄的格子對不齊"
                ),
                format!("[panel] markers: {which_en} not full-width, and the candidate cells would not line up"),
            ));
        } else {
            out.markers = markers;
        }
    }
    if let Some(size) = raw.page_size {
        // Above nine there is no key left to choose with. **One is allowed**
        // — yume itself allows it, and a page of one is a real setting: the
        // panel then says what Space would commit and nothing else.
        out.page_size = held(
            problems,
            "[panel] page_size",
            size,
            size.clamp(1, 9),
            &span(1, 9),
        );
    }
    // An unknown word leaves the default standing, the way an unknown
    // layout does: a config file is read once, and a typo in it must not
    // take the panel away.
    if let Some(display) = raw.display.as_deref().and_then(PanelDisplay::parse) {
        out.display = display;
    }
    if let Some(inline) = raw.inline_preedit.as_deref().and_then(InlinePreedit::parse) {
        out.inline_preedit = inline;
    }
}

/// **`[ghost_text]` into `out`**: the pause held to its declared range.
fn ghost_text_into(raw: RawGhostText, out: &mut GhostTextConfig, problems: &mut Vec<String>) {
    take!(raw => out; on, infill);
    if let Some(server) = raw.server.as_deref().and_then(GhostServer::parse) {
        out.server = server;
    }
    if let Some(endpoint) = raw.endpoint {
        out.endpoint = endpoint.trim().to_string();
    }
    if let Some(model) = raw.model {
        out.model = model.trim().to_string();
    }
    if let Some(wait) = raw.pause {
        out.pause = as_declared(problems, "ghost_text", "pause", wait, wait);
    }
}

/// **`[export]` into `out`.**
fn export_into(raw: RawExport, out: &mut ExportConfig, problems: &mut Vec<String>) {
    // **認不出來的紙張不許靜靜地變成 A5**：`a44`、`0x0`、`bogus` 都要說出口，
    // 同一個檔裏別的壞值每一條都說得出口。
    if let Some(page) = raw.page.as_deref() {
        if parse_page(page).is_none() {
            problems.push(said(
                format!(
                    "[export] page：不认得「{page}」——只能是 a4 a5 a6 b5 b6 letter \
                     16开 32开 大32开，或者「137x195」这样的毫米数"
                ),
                format!(
                    "[export] page：不認得「{page}」——只能是 a4 a5 a6 b5 b6 letter \
                     16開 32開 大32開，或者「137x195」這樣的毫米數"
                ),
                format!(
                    "[export] page: \"{page}\" is not a page size; only a4 a5 a6 b5 b6 letter \
                     16開 32開 大32開, or millimetres such as \"137x195\""
                ),
            ));
        }
    }
    if let Some(page) = raw.page.as_deref().and_then(parse_page) {
        out.page = page;
    }
    take!(raw => out; vertical, hanging, ruby_html, ruby_typst, ruby_markdown);
    if let Some(latin) = raw.vertical_latin.as_deref().and_then(VerticalLatin::parse) {
        out.vertical_latin = latin;
    }
    // An empty list is no list: the default stands rather than a page
    // with no font named at all.
    if let Some(fonts) = raw.font_family.as_deref().filter(|f| !f.trim().is_empty()) {
        out.font_family = fonts.trim().to_string();
    }
}

/// **The `[editor]` settings written under `[keys.flavor_items]`**
/// ([`FLAVOR_ITEMS_AS_SETTINGS`]), into `out`: read before `[editor]` is,
/// so a value `[editor]` writes is the one that stands.
fn flavor_items_as_settings(items: &toml::Table, out: &mut EditorConfig) {
    for (id, on) in items {
        match (id.as_str(), on.as_bool()) {
            ("heading_folds", Some(on)) => out.heading_folds = on,
            ("block_comment_lines", Some(on)) => out.block_comment_lines = on,
            _ => {}
        }
    }
}

/// **`[keys]` into `out`**, line by line: a line that cannot be bound is
/// left out and said.
fn keys_into(raw: RawKeys, out: &mut KeyConfig, problems: &mut Vec<String>) {
    // Warning: **Named and dropped in one place.** A right-hand side that is
    // none of the three kinds is left out — keys are not the *fallback*,
    // or the keys a misspelt name spells are its own letters going into
    // the manuscript. Saying so is not enough on its own either: the
    // warning scrolls past on the status line while the binding goes in,
    // and the key types `delete_slection` into a chapter one letter at a
    // time.
    let mut keys = KeyBindings::default();
    let mut shapes = yumete_cjk::KeyShapes::default();
    read_key_table(
        "normal",
        &raw.normal,
        &mut keys.normal,
        &mut keys.labels,
        &mut shapes.normal,
        problems,
    );
    read_key_table(
        "select",
        &raw.select,
        &mut keys.select,
        &mut keys.labels,
        &mut shapes.select,
        problems,
    );
    // Insert mode holds a run of keys (`j` of `jk`) without a menu, so a
    // `label` there names nothing, and its
    // tables are runs, not groups.
    let mut no_menu = HashMap::new();
    let mut runs_only = yumete_cjk::KeyShape::default();
    read_key_table(
        "insert",
        &raw.insert,
        &mut keys.insert,
        &mut no_menu,
        &mut runs_only,
        problems,
    );
    read_key_table(
        "table",
        &raw.table,
        &mut keys.table,
        &mut keys.labels,
        &mut shapes.table,
        problems,
    );
    out.normal = keys.normal;
    out.select = keys.select;
    out.insert = keys.insert;
    out.table = keys.table;
    out.labels = keys.labels;
    out.shapes = shapes;
    use yumete_cjk::actions::Place;
    out.prompt = read_place_table(Place::Prompt, &raw.prompt, problems);
    out.picker = read_place_table(Place::Picker, &raw.picker, problems);
    out.picker_list = read_place_table(Place::PickerList, &raw.picker_list, problems);
    out.sidebar = read_place_table(Place::Sidebar, &raw.sidebar, problems);
    out.field = read_place_table(Place::Field, &raw.field, problems);
    out.preview = read_place_table(Place::Preview, &raw.preview, problems);
    for (word, raw, out) in [
        ("helix", &raw.helix, &mut out.helix),
        ("vim", &raw.vim, &mut out.vim),
    ] {
        let mut labels = HashMap::new();
        let mut shapes = yumete_cjk::KeyShapes::default();
        read_key_table(
            &format!("{word}.normal"),
            &raw.normal,
            &mut out.normal,
            &mut labels,
            &mut shapes.normal,
            problems,
        );
        read_key_table(
            &format!("{word}.select"),
            &raw.select,
            &mut out.select,
            &mut labels,
            &mut shapes.select,
            problems,
        );
        let mut runs_only = yumete_cjk::KeyShape::default();
        read_key_table(
            &format!("{word}.insert"),
            &raw.insert,
            &mut out.insert,
            &mut HashMap::new(),
            &mut runs_only,
            problems,
        );
        out.labels = labels;
        out.shapes = shapes;
        for (name, _) in &raw.strays {
            problems.push(said(
                format!("[keys.{word}.{name}]：没有这张表，跳过了。一套键位自己的表有 normal、select、insert"),
                format!("[keys.{word}.{name}]：沒有這張表，跳過了。一套鍵位自己的表有 normal、select、insert"),
                format!(
                    "[keys.{word}.{name}] is not a table yumete reads, so it was skipped; \
                     a keymap's own tables are normal, select and insert"
                ),
            ));
        }
    }
    for (name, _) in &raw.strays {
        problems.push(said(
            format!("[keys.{name}]：没有这张表，跳过了。有 normal、select、insert、table、prompt、picker、picker_list、sidebar、field、preview"),
            format!("[keys.{name}]：沒有這張表，跳過了。有 normal、select、insert、table、prompt、picker、picker_list、sidebar、field、preview"),
            format!(
                "[keys.{name}] is not a table yumete reads, so it was skipped; \
                 the tables are normal, select, insert, table, prompt, picker, picker_list, sidebar, field and preview"
            ),
        ));
    }
    if let Some(level) = raw
        .flavor
        .as_ref()
        .and_then(|v| v.as_str())
        .and_then(FlavorLevel::parse)
    {
        out.flavor.level = level;
    }
    for (id, on) in &raw.flavor_items {
        if let (Some(item), Some(on)) = (FlavorItem::parse(id), on.as_bool()) {
            out.flavor.items.insert(item, on);
        }
    }
    if let Some(on) = raw.inherit.as_ref().and_then(toml::Value::as_bool) {
        out.inherit = on;
    }
    if let Some(preset) = raw
        .preset
        .as_ref()
        .and_then(toml::Value::as_str)
        .and_then(KeyPreset::parse)
    {
        out.preset = preset;
    }
}

/// What `[keys.*]` reads into, before it goes into [`KeyConfig`].
#[derive(Default)]
struct KeyBindings {
    normal: HashMap<String, Vec<String>>,
    select: HashMap<String, Vec<String>>,
    insert: HashMap<String, Vec<String>>,
    table: HashMap<String, Vec<String>>,
    labels: HashMap<String, String>,
}

/// One table over another, a nested table into the one it meets (helix's
/// `KeyTrieNode::merge`).
fn merge_key_tables(into: &mut toml::Table, from: toml::Table) {
    for (key, value) in from {
        match (into.get_mut(&key), value) {
            (Some(toml::Value::Table(mine)), toml::Value::Table(theirs)) => {
                merge_key_tables(mine, theirs)
            }
            (_, value) => {
                into.insert(key, value);
            }
        }
    }
}

/// **A key as helix writes it in a table** (`space`, `ret`, `minus`), in
/// this editor's spelling (`<space>`, `<enter>`, `-`). Anything else is
/// already this editor's (`x`, `C-s`, `<tab>`, a run such as `dj`).
///
/// `Err` for a helix name this editor cannot bind (`esc`, `ins`, `F1`, or a
/// modifier on a named key such as `C-space`): said and skipped, never read
/// as a run of its letters (`esc = …` would bind `e` `s` `c`, and every `e`
/// would then wait for the next key).
///
/// Public for `yumete --import helix`, which lists the keys it
/// leaves out rather than writing lines the config would then refuse.
#[allow(clippy::result_unit_err)]
pub fn helix_key(key: &str) -> Result<String, ()> {
    let mut mods = String::new();
    let mut base = key;
    while base.len() > 2 && ["C-", "A-", "S-"].iter().any(|m| base.starts_with(m)) {
        mods.push_str(&base[..2]);
        base = &base[2..];
    }
    // One character, or a run of keys (`dj`): this editor's spelling.
    let lower = base.to_ascii_lowercase();
    let named = match lower.as_str() {
        "ret" | "enter" => Some("enter"),
        "del" | "delete" => Some("delete"),
        "space" | "tab" | "backspace" | "up" | "down" | "left" | "right" | "home" | "end"
        | "pageup" | "pagedown" => Some(lower.as_str()),
        _ => None,
    };
    let single = match lower.as_str() {
        "minus" => Some('-'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        _ => None,
    };
    let unbindable = matches!(lower.as_str(), "esc" | "ins" | "insert" | "null")
        || (lower.len() > 1
            && lower.starts_with('f')
            && lower[1..].chars().all(|c| c.is_ascii_digit()));
    match (named, single) {
        _ if unbindable => Err(()),
        (_, Some(c)) => Ok(format!("{mods}{c}")),
        (Some(name), _) if mods.is_empty() => Ok(format!("<{name}>")),
        (Some("tab"), _) if mods == "S-" => Ok("<S-tab>".to_string()),
        (Some(_), _) => Err(()),
        (None, None) => Ok(key.to_string()),
    }
}

/// The line a key [`helix_key`] cannot read says.
fn unbindable_key(header: &str, key: &str) -> String {
    said(
        format!("[keys.{header}] {key}：这个键 yumete 绑不了，跳过了"),
        format!("[keys.{header}] {key}：這個鍵 yumete 綁不了，跳過了"),
        format!("[keys.{header}] {key}: yumete cannot bind this key, so it was skipped"),
    )
}

/// **One `[keys.<mode>]` table, line by line**: each binding goes in as a
/// run of keys and a list of commands, each line that cannot is said and
/// left out, and a nested table is a group whose keys follow the keys that
/// open it (`[keys.normal.space]` then `q` is `<space>q`), with `label` its
/// name. How it was written goes into `shape`: the groups, the order of the
/// lines, and a command row's own text.
///
/// **Inside a group's table four words are the group's, not keys**:
/// `label`, `sticky` and `inherit` set the group, and a table
/// with `run` in it is one command with its menu text,
/// `d = { run = ":!lazygit", label = "lazygit" }`. A run of keys spelt as one
/// of them is written flat, `"<space>run" = …`.
fn read_key_table(
    mode: &str,
    table: &toml::Table,
    out: &mut HashMap<String, Vec<String>>,
    labels: &mut HashMap<String, String>,
    shape: &mut yumete_cjk::KeyShape,
    problems: &mut Vec<String>,
) {
    /// The commands a right-hand side names, or `None` when it is not
    /// a command or a list of them.
    fn commands_of(value: &toml::Value) -> Option<Vec<String>> {
        match value {
            toml::Value::String(one) => Some(vec![one.clone()]),
            toml::Value::Array(many) => {
                let strings: Option<Vec<String>> = many
                    .iter()
                    .map(|v| v.as_str().map(str::to_string))
                    .collect();
                strings.filter(|s| !s.is_empty())
            }
            _ => None,
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn walk(
        header: &str,
        path: &str,
        // Inside a `[keys.<mode>.space]` table.
        space: bool,
        table: &toml::Table,
        out: &mut HashMap<String, Vec<String>>,
        labels: &mut HashMap<String, String>,
        shape: &mut yumete_cjk::KeyShape,
        // Where each run was written, to say which of two spellings won.
        spelt: &mut HashMap<String, String>,
        problems: &mut Vec<String>,
    ) {
        for (key, value) in table {
            let wrong = |problems: &mut Vec<String>| {
                problems.push(said(
                    format!("[keys.{header}] {key} 这一行写法不对，跳过了——右边写命令、命令列表或键表"),
                    format!("[keys.{header}] {key} 這一行寫法不對，跳過了——右邊寫命令、命令列表或鍵表"),
                    format!(
                        "[keys.{header}] {key}: the right side must be a command, a list of commands, or a table of keys, so it was skipped"
                    ),
                ));
            };
            // A group's own words, in the group's own table.
            if !path.is_empty() {
                match key.as_str() {
                    "label" => {
                        match value {
                            toml::Value::String(name) => {
                                labels.insert(path.to_string(), name.clone());
                            }
                            // 草稿
                            _ => problems.push(said(
                                format!("[keys.{header}] label 只能是一段文字，跳过了"),
                                format!("[keys.{header}] label 只能是一段文字，跳過了"),
                                format!("[keys.{header}] label must be text, so it was skipped"),
                            )),
                        }
                        continue;
                    }
                    "sticky" | "inherit" => {
                        let group = shape.groups.iter_mut().rev().find(|g| g.path == path);
                        match (value.as_bool(), group) {
                            (Some(on), Some(group)) if key == "sticky" => group.sticky = on,
                            (Some(on), Some(group)) => group.inherit = on,
                            _ => problems.push(said(
                                format!("[keys.{header}] {key} 只能是 true 或 false，跳过了"),
                                format!("[keys.{header}] {key} 只能是 true 或 false，跳過了"),
                                format!("[keys.{header}] {key} must be true or false, so it was skipped"),
                            )),
                        }
                        continue;
                    }
                    "run" => {
                        // Read by the table that holds it, as one command.
                        continue;
                    }
                    _ => {}
                }
            }
            let Ok(key_written) = helix_key(key) else {
                problems.push(unbindable_key(header, key));
                continue;
            };
            let run = format!("{path}{key_written}");
            let commands: Vec<String> = match value {
                // **One command and its menu text** (`{ run = …, label = … }`).
                toml::Value::Table(inner) if inner.contains_key("run") => {
                    let Some(commands) = inner.get("run").and_then(commands_of) else {
                        wrong(problems);
                        continue;
                    };
                    for (word, said_here) in inner {
                        match (word.as_str(), said_here) {
                            ("run", _) => {}
                            ("label", toml::Value::String(text)) => {
                                shape.says.insert(run.clone(), text.clone());
                            }
                            _ => problems.push(said(
                                format!("[keys.{header}.{key}] {word}：一条命令只写 run 和 label，跳过了"),
                                format!("[keys.{header}.{key}] {word}：一條命令只寫 run 和 label，跳過了"),
                                format!("[keys.{header}.{key}] {word}: a command takes only run and label, so it was skipped"),
                            )),
                        }
                    }
                    commands
                }
                toml::Value::Table(inner) => {
                    shape.groups.push(yumete_cjk::KeyGroup {
                        path: run.clone(),
                        sticky: false,
                        inherit: true,
                    });
                    shape.order.push(run.clone());
                    // `[keys.normal.space]`: the Space group, not the Space key.
                    let space = space
                        || (path.is_empty() && yumete_cjk::actions::written(&key_written) == " ");
                    if space {
                        shape.in_space_table.insert(run.clone());
                    }
                    walk(
                        &format!("{header}.{key}"),
                        &run,
                        space,
                        inner,
                        out,
                        labels,
                        shape,
                        spelt,
                        problems,
                    );
                    continue;
                }
                value => match commands_of(value) {
                    Some(commands) => commands,
                    None => {
                        wrong(problems);
                        continue;
                    }
                },
            };
            if key.is_empty() {
                continue;
            }
            match commands
                .iter()
                .find(|one| yumete_cjk::actions::bound(one).is_none())
            {
                None => {
                    if space {
                        shape.in_space_table.insert(run.clone());
                    }
                    // **Two spellings of one key** (`"<space>bx"` and
                    // `[keys.normal.space.b] x`): the later wins, and is said.
                    let here = format!("[keys.{header}] {key}");
                    if let Some(was) = spelt.insert(run.clone(), here.clone()) {
                        // 草稿
                        problems.push(said(
                            format!("{here} 与 {was} 是同一个键，用的是后写的 {here}"),
                            format!("{here} 與 {was} 是同一個鍵，用的是後寫的 {here}"),
                            format!("{here} and {was} are one key; the later, {here}, is used"),
                        ));
                    }
                    out.insert(run.clone(), commands);
                    shape.order.push(run);
                }
                Some(bad) => problems.push(said(
                    format!(
                        "[keys.{header}] {key} = \"{bad}\" 不是动作名，这一条没装上——\
                         动作名看 `:keymap-actions`，一串按键要写成 \"@{bad}\""
                    ),
                    format!(
                        "[keys.{header}] {key} = \"{bad}\" 不是動作名，這一條没裝上——\
                         動作名看 `:keymap-actions`，一串按鍵要寫成 \"@{bad}\""
                    ),
                    format!(
                        "[keys.{header}] {key} = \"{bad}\" is not an action, so it was not bound; \
                         :keymap-actions lists them, and a string of keys is written \"@{bad}\""
                    ),
                )),
            }
        }
    }
    walk(
        mode,
        "",
        false,
        table,
        out,
        labels,
        shape,
        &mut HashMap::new(),
        problems,
    );
}

/// **`[keys.prompt]`, `[keys.picker]` or `[keys.sidebar]`, line by line**:
/// one key a line, and a name only from that place's list.
/// Each line that cannot go in is said and left out, as in the modes'
/// tables ([`read_key_table`]).
fn read_place_table(
    place: yumete_cjk::actions::Place,
    table: &toml::Table,
    problems: &mut Vec<String>,
) -> HashMap<String, Vec<String>> {
    let header = place.name();
    let mut out = HashMap::new();
    for (key, value) in table {
        let Ok(run) = helix_key(key) else {
            problems.push(unbindable_key(header, key));
            continue;
        };
        // A run (`gg`) or a nested table: these places have no groups.
        let one_key = yumete_cjk::actions::written(&run)
            .chars()
            .filter(|&c| c != yumete_cjk::actions::ALT)
            .count()
            == 1;
        if !one_key || value.is_table() {
            problems.push(said(
                format!("[keys.{header}] {key}：这张表一行只绑一个键，跳过了"),
                format!("[keys.{header}] {key}：這張表一行只綁一個鍵，跳過了"),
                format!(
                    "[keys.{header}] {key}: this table binds one key a line, so it was skipped"
                ),
            ));
            continue;
        }
        let commands: Option<Vec<String>> = match value {
            toml::Value::String(one) => Some(vec![one.clone()]),
            toml::Value::Array(many) => many
                .iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect::<Option<Vec<String>>>()
                .filter(|s| !s.is_empty()),
            _ => None,
        };
        let Some(commands) = commands else {
            problems.push(said(
                format!("[keys.{header}] {key} 这一行写法不对，跳过了——右边写命令、命令列表或键表"),
                format!("[keys.{header}] {key} 這一行寫法不對，跳過了——右邊寫命令、命令列表或鍵表"),
                format!(
                    "[keys.{header}] {key}: the right side must be a command, a list of commands, or a table of keys, so it was skipped"
                ),
            ));
            continue;
        };
        match commands.iter().find(|one| place.bound(one).is_none()) {
            None => {
                out.insert(run, commands);
            }
            Some(bad) => problems.push(said(
                format!(
                    "[keys.{header}] {key} = \"{bad}\" 不是动作名，这一条没装上——\
                     动作名看 `:keymap-actions`，一串按键要写成 \"@{bad}\""
                ),
                format!(
                    "[keys.{header}] {key} = \"{bad}\" 不是動作名，這一條没裝上——\
                     動作名看 `:keymap-actions`，一串按鍵要寫成 \"@{bad}\""
                ),
                format!(
                    "[keys.{header}] {key} = \"{bad}\" is not an action, so it was not bound; \
                     :keymap-actions lists them, and a string of keys is written \"@{bad}\""
                ),
            )),
        }
    }
    out
}

fn parse_line_numbers(value: &str) -> LineNumbers {
    match value.trim().to_ascii_lowercase().as_str() {
        "relative" | "rel" => LineNumbers::Relative,
        "none" | "off" | "false" => LineNumbers::None,
        _ => LineNumbers::Absolute,
    }
}

/// `#rrggbb` as three bytes, or `None` for anything that is not one.
///
/// Warning: **It must not panic.** A gate of `hex.len() != 6` — a count of
/// *bytes* — followed by cutting the digits with `&hex[0..2]` slices six bytes
/// that are not six ASCII characters through the middle of a codepoint:
/// `ink = "#aあbc"` is exactly six bytes, and yumete would die on start-up
/// with a Rust backtrace and exit 101, every launch, until the reader found
/// and edited the file by hand.
///
/// Worse than the usual panic: the config is read in `main` **before**
/// `install_panic_hook` and the `catch_unwind` around the editor, so there
/// would be no line in `yumete.log` and no draft rescue either. Ten keys
/// reach here — the eight `[theme]` colours and `[panel] ink`/`paper`.
///
/// So it asks for ASCII hex digits, which is what the format is.
pub fn parse_hex(value: &str) -> Option<(u8, u8, u8)> {
    let hex = value.trim().trim_start_matches('#').as_bytes();
    if hex.len() != 6 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let pair = |i: usize| -> u8 {
        let digit = |b: u8| (b as char).to_digit(16).unwrap_or(0) as u8;
        digit(hex[i]) * 16 + digit(hex[i + 1])
    };
    Some((pair(0), pair(2), pair(4)))
}

#[cfg(test)]
mod runner_tests {
    use super::*;

    /// A colour value that is not `#rrggbb` is refused, never fatal.
    ///
    /// The byte-length gate let six bytes of non-ASCII through and then sliced
    /// them at 2/4, which is a panic **before the panic hook is installed** —
    /// no log, no draft rescue, and an editor that would not start until the
    /// reader edited the config by hand. `lib.rs`'s own comment two hundred
    /// lines up says a typo must not take the panel away.
    #[test]
    fn a_colour_that_is_not_a_colour_is_refused_rather_than_fatal() {
        assert_eq!(parse_hex("#1a2B3c"), Some((0x1a, 0x2b, 0x3c)));
        assert_eq!(parse_hex("  1a2b3c  "), Some((0x1a, 0x2b, 0x3c)));
        for bad in [
            "#aあbc",  // six bytes, four characters — the crash
            "#あいう", // nine bytes, three characters
            "#12345",
            "#1234567",
            "",
            "#zzzzzz",
            "#12 34 5",
            "＃１２３４５６", // full-width, and not hex at all
        ] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_placeholder_is_one_whole_argument() {
        let r = Runner {
            run: "tinymist preview --no-open {file}".into(),
            kind: RunKind::Server,
        };
        // **Nothing in a file name can start a second command**: there is no
        // shell, and the substitution never re-splits.
        let argv = r.argv("/書/第一章;rm -rf ~.md").unwrap();
        assert_eq!(
            argv,
            ["tinymist", "preview", "--no-open", "/書/第一章;rm -rf ~.md"]
        );
        // A quoted argument stays one argument.
        let r = Runner {
            run: "fmt --style \"a b\" {file}".into(),
            kind: RunKind::Once,
        };
        assert_eq!(r.argv("x.md").unwrap(), ["fmt", "--style", "a b", "x.md"]);
    }

    #[test]
    fn a_line_that_would_not_do_what_it_says_is_a_config_error() {
        for bad in [
            "rumdl {file} | tee log",
            "fmt {file} && echo done",
            "fmt {file} > out",
            "fmt $(echo {file})",
            "fmt {fil}",
            "fmt \"{file}",
            "   ",
        ] {
            let r = Runner {
                run: bad.into(),
                kind: RunKind::Once,
            };
            assert!(r.fault().is_some(), "{bad:?} should be refused");
        }
        let good = Runner {
            run: "rumdl check --fix {file}".into(),
            kind: RunKind::Once,
        };
        assert_eq!(good.fault(), None);
    }

    #[test]
    fn a_language_declares_its_commands() {
        let config = Config::from_toml(
            "[language.typst]\npreview = { run = \"tinymist preview {file}\", kind = \"server\" }\n\
             [language.markdown]\nformat = { run = \"rumdl check --fix {file}\" }\n",
        );
        let typst = config.language.get("typst").expect("typst");
        assert_eq!(typst["preview"].kind, RunKind::Server);
        assert_eq!(config.language["markdown"]["format"].kind, RunKind::Once);
    }

    /// **Mojo formats out of the box**: `mojo format` as a filter, so the
    /// text goes in on standard input and `u` takes it back.
    #[test]
    fn mojo_comes_with_a_formatter_that_a_verb_of_your_own_replaces() {
        let bare = Config::from_toml("");
        assert_eq!(
            bare.language["mojo"]["format"],
            Runner {
                run: "mojo format -q -".into(),
                kind: RunKind::Filter,
            }
        );
        assert_eq!(bare.language, factory_runners());
        assert_eq!(
            bare.language["mojo"]["format"].argv("/書/a.mojo").unwrap(),
            ["mojo", "format", "-q", "-"],
            "the file goes in on standard input, not by name"
        );

        // A verb written replaces that verb, and adds to the rest.
        let mine = Config::from_toml(
            "[language.mojo]\nformat = { run = \"pixi run mojo format {file}\" }\n\
             check = { run = \"mojo build {file}\" }\n",
        );
        assert_eq!(mine.language["mojo"]["format"].kind, RunKind::Once);
        assert_eq!(mine.language["mojo"]["check"].run, "mojo build {file}");

        // `run = ""` takes it away, and is not a complaint.
        let (off, problems) =
            Config::from_toml_saying("[language.mojo]\nformat = { run = \"\" }\n");
        assert!(!off.language.contains_key("mojo"), "{:?}", off.language);
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// `[lsp.<語言>]` — 哪個程序替這種文件說話（#53/#54）。
    #[test]
    fn a_language_server_is_named_by_its_language() {
        // 三種現成的，一個字都不用寫。
        let bare = Config::from_toml("");
        let named = |c: &Config, lang: &str| -> Vec<String> {
            c.lsp[lang].iter().map(|s| s.command.clone()).collect()
        };
        assert_eq!(named(&bare, "rust"), ["rust-analyzer"]);
        assert_eq!(named(&bare, "go"), ["gopls"]);
        // helix's list for every language yumete colours, with
        // its arguments: `jdtls` alone, `typescript-language-server --stdio`.
        assert_eq!(named(&bare, "java"), ["jdtls"]);
        assert_eq!(bare.lsp["tsx"][0].args, ["--stdio"]);
        for language in [
            "ada",
            "bash",
            "c",
            "cpp",
            "css",
            "gas",
            "go",
            "html",
            "java",
            "javascript",
            "json",
            "lua",
            "mojo",
            "nasm",
            "pascal",
            "python",
            "r",
            "rust",
            "toml",
            "tsx",
            "typescript",
            "yaml",
            "zig",
        ] {
            assert!(
                bare.lsp.contains_key(language),
                "{language} has helix's server"
            );
        }
        // Warning: **python 是一串**：它没有那個顯然的答案（helix 列了五個），填一個
        // 等於替人在五個裏猜一個。
        //
        // Warning: **次序是有意的：能講文檔的在前，`ruff` 墊底**（量過）。ruff 問
        // 符號一律回 `null`——它聲稱 `hoverProvider: true`，可它的 hover 只解釋
        // 自己的規則碼。照 helix 那個次序它排第二，同時裝了 ruff 和 pylsp 的機器
        // 就挑中前者，按 `空格 k` 什麽都看不到。
        assert_eq!(
            named(&bare, "python"),
            ["ty", "pylsp", "jedi-language-server", "ruff"]
        );
        assert_eq!(
            bare.lsp["python"][0].args,
            ["server"],
            "每個候選帶自己的參數"
        );
        assert!(bare.lsp["python"][1].args.is_empty(), "pylsp 不帶參數");
        assert_eq!(
            bare.lsp["python"][3].args,
            ["server"],
            "ruff 要 `ruff server`"
        );

        // 一個的寫法。
        let config = Config::from_toml(
            "[lsp.rust]
command = \"rust-analyzer\"
args = [\"--log-file\", \"/tmp/ra.log\"]
",
        );
        assert_eq!(config.lsp["rust"][0].args, ["--log-file", "/tmp/ra.log"]);
        // …and the ones nobody mentioned are still there.
        assert_eq!(named(&config, "go"), ["gopls"]);

        // Warning: **一串的寫法，而且一串「表」**——每個候選的參數不一樣，所以一串名字
        // 表達不了（`ruff server`、`ty server`，而 `jedi-language-server` 不帶）。
        let several = Config::from_toml(
            "[[lsp.python]]
command = \"basedpyright-langserver\"
args = [\"--stdio\"]

[[lsp.python]]
command = \"pylsp\"
",
        );
        assert_eq!(
            named(&several, "python"),
            ["basedpyright-langserver", "pylsp"]
        );
        assert_eq!(several.lsp["python"][0].args, ["--stdio"]);
        assert!(several.lsp["python"][1].args.is_empty());

        // Warning: **空的命令是「這種語言不要服務器」**，不是「用默認那個」。
        let off = Config::from_toml(
            "[lsp.rust]
command = \"\"
",
        );
        assert!(off.lsp["rust"][0].command.is_empty(), "關掉了");
    }

    /// **`[lsp."*"]` runs beside each language's own** (#1117): after them,
    /// once where a language already names the same program, and not where
    /// it is excepted. Nothing comes filled in.
    #[test]
    fn a_server_for_every_language_comes_after_each_language_s_own() {
        assert!(
            Config::from_toml("").every_language.is_empty(),
            "nothing filled in"
        );
        let config = Config::from_toml(
            "[lsp.\"*\"]
command = \"harper-ls\"
args = [\"--stdio\"]
except = [\"toml\"]

[lsp.rust]
command = \"rust-analyzer\"

[[lsp.go]]
command = \"gopls\"
[[lsp.go]]
command = \"harper-ls\"

[lsp.yaml]
command = \"\"
",
        );
        assert!(!config.lsp.contains_key("*"), "not a language");
        let names = |language: &str| -> Vec<String> {
            config
                .servers(language)
                .iter()
                .map(|s| s.command.clone())
                .collect()
        };
        assert_eq!(names("rust"), ["rust-analyzer", "harper-ls"]);
        assert_eq!(config.servers("rust")[1].args, ["--stdio"]);
        assert_eq!(names("go"), ["gopls", "harper-ls"], "started once");
        assert_eq!(names("toml"), ["taplo", "tombi"], "excepted");
        assert_eq!(
            names("yaml"),
            ["harper-ls"],
            "`command = \"\"` is its own servers only"
        );
        assert_eq!(names("text"), ["harper-ls"], "a file of no language too");
        assert!(config.every_language_serves("text"));
        assert!(!config.every_language_serves("toml"));
    }

    /// **`except` on a language is said, not dropped**: there it would read as
    /// 「not this language」, which is `command = ""`.
    #[test]
    fn except_on_one_language_is_said() {
        let (_, problems) = Config::from_toml_saying(
            "[lsp.rust]
command = \"rust-analyzer\"
except = [\"go\"]

[lsp.\"*\"]
command = \"harper-ls\"
except = [\"toml\"]
",
        );
        let said: Vec<&String> = problems.iter().filter(|p| p.contains("except")).collect();
        assert_eq!(said.len(), 1, "{problems:?}");
        assert!(said[0].contains("[lsp.rust]"), "{said:?}");
    }

    /// **`config` is helix's**: any table, kept as written to go
    /// out as JSON; the factory entries carry helix's where it matters.
    #[test]
    fn a_language_server_takes_helix_s_config() {
        let bare = Config::from_toml("");
        // The vscode servers register no formatter without `provideFormatter`.
        for language in ["css", "html", "json"] {
            let first = &bare.lsp[language][0];
            assert_eq!(
                first.config.as_ref().map(|c| &c["provideFormatter"]),
                Some(&serde_json::json!(true)),
                "{language}"
            );
        }
        assert_eq!(
            bare.lsp["json"][0].config.as_ref().unwrap()["json"]["validate"]["enable"],
            true
        );
        assert_eq!(
            bare.lsp["css"][0].config.as_ref().unwrap()["css"]["validate"]["enable"],
            true
        );
        assert_eq!(
            bare.lsp["toml"][0].config,
            Some(serde_json::json!({})),
            "taplo's empty table, as helix's"
        );
        assert_eq!(bare.lsp["html"][1].config, None, "superhtml has none");
        assert_eq!(bare.lsp["rust"][0].config, None);

        // Inline, as a sub-table, nested and in a list: all of it is kept.
        let config = Config::from_toml(
            "[lsp.go]
command = \"golangci-lint-langserver\"
config = { command = [\"golangci-lint\", \"run\", \"--output.json.path=stdout\"] }

[lsp.rust]
command = \"rust-analyzer\"
[lsp.rust.config]
check.command = \"clippy\"
cargo.features = \"all\"
files = { watcher = \"server\", exclude = [] }
",
        );
        assert_eq!(
            config.lsp["go"][0].config,
            Some(
                serde_json::json!({ "command": ["golangci-lint", "run", "--output.json.path=stdout"] })
            )
        );
        assert_eq!(
            config.lsp["rust"][0].config,
            Some(serde_json::json!({
                "check": { "command": "clippy" },
                "cargo": { "features": "all" },
                "files": { "watcher": "server", "exclude": [] },
            }))
        );
        let several = Config::from_toml(
            "[[lsp.html]]
command = \"vscode-html-language-server\"
args = [\"--stdio\"]
config = { provideFormatter = false, n = 2, x = 1.5 }

[[lsp.html]]
command = \"superhtml\"
args = [\"lsp\"]
",
        );
        assert_eq!(
            several.lsp["html"][0].config,
            Some(serde_json::json!({ "provideFormatter": false, "n": 2, "x": 1.5 }))
        );
        // Warning: **Named is replaced, not merged**: no `config`, none.
        assert_eq!(several.lsp["html"][1].config, None);
        let plain = Config::from_toml(
            "[lsp.json]\ncommand = \"vscode-json-language-server\"\nargs = [\"--stdio\"]\n",
        );
        assert_eq!(
            plain.lsp["json"][0].config, None,
            "the factory's is not carried into a named entry"
        );
    }
}

#[cfg(test)]
mod tests {
    /// **`heading_folds` and `block_comment_lines` are `[editor]`
    /// settings**, on by default; written under `[keys.flavor_items]` they
    /// are read as the setting without a complaint, and `[editor]` wins.
    #[test]
    fn heading_folds_and_block_comment_lines_are_settings_read_where_they_were() {
        let (c, said) = Config::from_toml_saying("");
        assert!(c.editor.heading_folds && c.editor.block_comment_lines && said.is_empty());
        let (c, said) = Config::from_toml_saying(
            "[keys.flavor_items]\nheading_folds = false\nblock_comment_lines = false\n",
        );
        assert!(
            !c.editor.heading_folds && !c.editor.block_comment_lines,
            "under [keys.flavor_items]"
        );
        assert!(said.is_empty(), "{said:?}");
        let (c, _) = Config::from_toml_saying(
            "[editor]\nheading_folds = true\n[keys.flavor_items]\nheading_folds = false\n",
        );
        assert!(c.editor.heading_folds, "[editor] wins");
    }

    /// A Homebrew install must find `yume-data` on **both** platforms.
    ///
    /// The two formulae meet in `<prefix>/share/yumete` and nowhere else. On
    /// macOS `current_exe()` keeps the symlink, so climbing from
    /// `/opt/homebrew/bin/yumete` lands there; on Linux it resolves through
    /// `/proc/self/exe` to the cellar, and climbing lands in the *formula's
    /// own* directory instead — which is why `$HOMEBREW_PREFIX` is consulted
    /// first. Without it the Linux tarballs would install an editor that can
    /// never see the data formula.
    /// **The page counts are 1–4, and anything else is said**:
    /// `pages_vertical` and `pages_horizontal`.
    #[test]
    fn page_counts_outside_one_to_four_are_said() {
        let (config, problems) =
            Config::from_toml_saying("[editor]\npages_vertical = 7\npages_horizontal = 0\n");
        assert_eq!(config.editor.pages_vertical, 4);
        assert_eq!(config.editor.pages_horizontal, 1);
        assert!(
            problems.iter().any(|p| p.contains("pages_vertical")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("pages_horizontal")),
            "{problems:?}"
        );
        // The old key is an unknown one now, which the loader reports as the
        // file failing (`describe`).
        assert!(
            toml::from_str::<RawConfig>("[editor]\nbands = 2\n").is_err(),
            "the old key is not read"
        );
    }

    #[test]
    fn a_homebrew_install_finds_the_shared_prefix_on_both_platforms() {
        use super::{prefix_data_dirs, Path, PathBuf};
        let shared = PathBuf::from("/opt/homebrew/share/yumete");

        // macOS: the symlinked path, no HOMEBREW_PREFIX needed.
        assert_eq!(
            prefix_data_dirs(None, Some(Path::new("/opt/homebrew/bin/yumete"))),
            vec![shared.clone()]
        );

        // Linux: the resolved cellar path. Climbing alone misses.
        let cellar = Path::new("/opt/homebrew/Cellar/yumete/0.1.0/bin/yumete");
        assert_eq!(
            prefix_data_dirs(None, Some(cellar)),
            vec![PathBuf::from(
                "/opt/homebrew/Cellar/yumete/0.1.0/share/yumete"
            )],
            "climbing from the cellar cannot reach the shared prefix"
        );
        assert!(
            prefix_data_dirs(Some("/opt/homebrew"), Some(cellar)).contains(&shared),
            "…so $HOMEBREW_PREFIX has to carry it"
        );

        // A manual /usr/local install has neither the cellar nor the variable.
        assert_eq!(
            prefix_data_dirs(Some(""), Some(Path::new("/usr/local/bin/yumete"))),
            vec![PathBuf::from("/usr/local/share/yumete")],
            "an empty HOMEBREW_PREFIX is not a directory"
        );
    }

    /// A system-wide 宇浩 install is found even where `$XDG_DATA_DIRS` is unset.
    ///
    /// On Linux `yuman` installs `share/yume/` into `/usr/share` when it is not
    /// installing for one user, and the spec's default is what points there. A
    /// desktop session sets the variable; a bare terminal, an `ssh` login and a
    /// systemd user unit often do not — so reading only the variable lost the
    /// system install in exactly the places a writer is most likely to be.
    #[cfg(not(windows))]
    #[test]
    fn a_system_wide_install_is_found_without_xdg_data_dirs() {
        use super::{shared_data_dirs, PathBuf};
        assert_eq!(
            shared_data_dirs(None),
            vec![
                PathBuf::from("/usr/local/share/yume"),
                PathBuf::from("/usr/share/yume")
            ],
            "unset means the spec's default, not nothing"
        );
        // An empty (or blank) setting is not「這臺機器没有共用目錄」either —
        // it is a shell that exported the variable without a value.
        assert_eq!(shared_data_dirs(Some(" ")), shared_data_dirs(None));
        assert_eq!(
            shared_data_dirs(Some("/opt/share::/usr/share")),
            vec![
                PathBuf::from("/opt/share/yume"),
                PathBuf::from("/usr/share/yume")
            ],
            "a set list replaces the default, empty entries dropped"
        );
    }

    use super::*;

    /// **A keymap's own lines**: `[keys.vim.normal]` holds under
    /// vim only; an unknown mode under it is said.
    #[test]
    fn a_keymap_has_lines_of_its_own() {
        let (c, said) = Config::from_toml_saying(
            "[keys.vim.normal]\n\"<tab>\" = \"goto_next_buffer\"\n[keys.helix.insert]\nj = { k = \"normal_mode\" }\n[keys.vim.visual]\nx = \"delete_selection\"\n",
        );
        assert_eq!(
            c.keys.vim.normal.get("<tab>").map(|v| v[0].as_str()),
            Some("goto_next_buffer")
        );
        assert!(
            c.keys.helix.normal.is_empty() && c.keys.normal.is_empty(),
            "not shared, not helix's"
        );
        assert!(
            c.keys.helix.insert.contains_key("jk"),
            "{:?}",
            c.keys.helix.insert
        );
        assert!(
            said.iter().any(|s| s.contains("[keys.vim.visual]")),
            "{said:?}"
        );
    }

    #[test]
    fn defaults_when_empty() {
        let c = Config::from_toml("");
        // Eight, the terminal's own tab stop and every other tool's (#374).
        assert_eq!(c.editor.tab_width, 8);
        assert_eq!(c.editor.line_numbers, LineNumbers::Absolute);
        assert_eq!(c.editor.scrolloff, 5);
        assert_eq!(
            c.theme.name, "ink",
            "the name is ASCII; 墨香 is what it means"
        );
        assert_eq!(c.theme.dark.ink, (0xD2, 0xCE, 0xC4));
        assert!(c.keys.normal.is_empty());
    }

    #[test]
    fn parses_settings_and_theme() {
        let c = Config::from_toml(
            r##"
            [editor]
            tab_width = 2
            line_numbers = "relative"
            scrolloff = 5

            [theme]
            mode = "light"
            ink = "#204060"
            paper_light = "#FFFEF8"
            "##,
        );
        assert_eq!(c.editor.tab_width, 2);
        assert_eq!(c.editor.line_numbers, LineNumbers::Relative);
        assert_eq!(c.editor.scrolloff, 5);
        assert_eq!(c.theme.mode, Mode::Light);
        // Two anchors named, and every rung between them moves with the pair.
        assert_eq!(c.theme.dark.ink, (0x20, 0x40, 0x60));
        assert_eq!(c.theme.light.paper, (0xFF, 0xFE, 0xF8));
    }

    #[test]
    fn the_commit_method_is_written_in_yumes_own_words() {
        // Nothing said leaves the question to the input method, which answers
        // it per scheme — a default here would pin 拼音's 整句 onto 靈明.
        assert_eq!(Config::from_toml("").ime.commit, None);
        let commit = |line: &str| Config::from_toml(line).ime.commit;
        assert_eq!(
            commit("[ime]\ncommit = \"fluency\"").as_deref(),
            Some("fluency")
        );
        // 自動上屏 is what the habit calls 唯一, and it comes out as yume's tag.
        assert_eq!(
            commit("[ime]\ncommit = \"auto\"").as_deref(),
            Some("unique")
        );
        // A word that is not one of the three is dropped rather than passed on
        // as something no front end can read.
        assert_eq!(commit("[ime]\ncommit = \"slow\""), None);
    }

    /// The system's input method is asked to stand down out of the box, and a
    /// word nobody meant leaves it that way rather than silently turning the
    /// feature off.
    #[test]
    fn the_system_input_method_stands_down_unless_told_otherwise() {
        let system = |line: &str| Config::from_toml(line).ime.system;
        assert_eq!(system(""), SystemImePolicy::Auto);
        assert_eq!(system("[ime]\nsystem = \"auto\""), SystemImePolicy::Auto);
        assert_eq!(system("[ime]\nsystem = \"keep\""), SystemImePolicy::Keep);
        assert_eq!(system("[ime]\nsystem = \"kept\""), SystemImePolicy::Auto);
        assert!(SystemImePolicy::is_written("keep"));
        assert!(!SystemImePolicy::is_written("kept"));
    }

    /// **The selection highlight**: off, its case rule `respect` unless one
    /// of its three words is written, anything else said and left as it was.
    #[test]
    fn the_selection_highlight_reads_its_three_settings() {
        let factory = Config::from_toml("");
        assert!(!factory.editor.selection_highlight && !factory.editor.selection_highlight_glyphs);
        assert_eq!(factory.editor.selection_highlight_case, "respect");
        let c = Config::from_toml(
            "[editor]\nselection_highlight = true\nselection_highlight_case = \"by_place\"\nselection_highlight_glyphs = true\n",
        );
        assert!(c.editor.selection_highlight && c.editor.selection_highlight_glyphs);
        assert_eq!(c.editor.selection_highlight_case, "by_place");
        let text = "[editor]\nselection_highlight_case = \"smart\"\n";
        let raw: RawConfig = toml::from_str(text).unwrap();
        let mut said = Vec::new();
        Config::complain_about(&raw, &mut said);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            Config::from_toml(text).editor.selection_highlight_case,
            "respect"
        );
    }

    /// **Whitespace marks**: off, `⋅` and `⇥` unless written otherwise; its
    /// five words and no other; each glyph one character one cell wide, as
    /// the indent guide's, anything else said and the factory's kept.
    #[test]
    fn whitespace_marks_read_their_mode_and_two_glyphs() {
        let factory = Config::from_toml("");
        assert_eq!(factory.editor.whitespace, "off");
        assert_eq!(factory.editor.whitespace_space_character, "\u{22c5}");
        assert_eq!(factory.editor.whitespace_tab_character, "\u{21e5}");
        for word in WHITESPACE_WORDS {
            let c = Config::from_toml(&format!("[editor]\nwhitespace = \"{word}\"\n"));
            assert_eq!(c.editor.whitespace, *word);
        }
        let text = "[editor]\nwhitespace = \"none\"\n";
        let raw: RawConfig = toml::from_str(text).unwrap();
        let mut said = Vec::new();
        Config::complain_about(&raw, &mut said);
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(Config::from_toml(text).editor.whitespace, "off");
        let (c, said) = Config::from_toml_saying(
            "[editor]\nwhitespace_space_character = \".\"\nwhitespace_tab_character = \">\"\n",
        );
        assert!(said.is_empty(), "{said:?}");
        assert_eq!(
            (
                c.editor.whitespace_space_character.as_str(),
                c.editor.whitespace_tab_character.as_str()
            ),
            (".", ">")
        );
        // Two characters, none, and one two cells wide are each refused.
        for bad in ["..", "", "\u{6c34}"] {
            let (c, said) = Config::from_toml_saying(&format!(
                "[editor]\nwhitespace_space_character = \"{bad}\"\nwhitespace_tab_character = \"{bad}\"\n"
            ));
            assert_eq!(said.len(), 2, "{bad:?}: {said:?}");
            assert_eq!(c.editor.whitespace_space_character, "\u{22c5}", "{bad:?}");
            assert_eq!(c.editor.whitespace_tab_character, "\u{21e5}", "{bad:?}");
        }
    }

    /// End-of-line diagnostics: off unless asked; three words, helix's five
    /// read as the three they mean, anything else said and left as it was.
    #[test]
    fn end_of_line_diagnostics_take_three_words_and_read_helix_s_five() {
        let eol = |word: &str| {
            let text = format!("[editor]\nend_of_line_diagnostics = \"{word}\"\n");
            let raw: RawConfig = toml::from_str(&text).unwrap();
            let mut said = Vec::new();
            Config::complain_about(&raw, &mut said);
            (
                Config::from_toml(&text).editor.end_of_line_diagnostics,
                said,
            )
        };
        assert_eq!(Config::from_toml("").editor.end_of_line_diagnostics, "off");
        for (word, means) in [
            ("off", "off"),
            ("basic", "basic"),
            ("full", "full"),
            ("disable", "off"),
            ("error", "basic"),
            ("warning", "basic"),
            ("info", "full"),
            ("hint", "full"),
        ] {
            assert_eq!(eol(word), (means.to_string(), Vec::new()), "{word}");
        }
        let (kept, said) = eol("loud");
        assert_eq!(kept, "off");
        assert_eq!(said.len(), 1);
        assert!(said[0].contains("off、basic、full"), "{said:?}");
    }

    #[test]
    fn parses_keymap_aliases() {
        let c = Config::from_toml(
            r#"
            [keys.normal]
            "j" = "@h"
            "J" = "@kJ"
            "toolong" = "@x"
            "#,
        );
        assert_eq!(c.keys.normal.get("j").map(|v| v[0].as_str()), Some("@h"));
        // The right-hand side may be a whole sequence: one config line puts
        // vi's join back on `J` without the editor keeping two spellings.
        assert_eq!(c.keys.normal.get("J").map(|v| v[0].as_str()), Some("@kJ"));
        // …and so may the left (#428).
        assert_eq!(
            c.keys.normal.get("toolong").map(|v| v[0].as_str()),
            Some("@x")
        );
    }

    /// **A right-hand side that is none of the three kinds is left out**, not
    /// installed with a warning beside it: were keys the *fallback*,
    /// `delete_slection` would go in and press itself — d, e, l, e, t, e… into
    /// the chapter — while the warning scrolled past on the status line. The
    /// two are one test, or one of them would keep no teeth.
    ///
    /// **`"zz" = "save"` is why the kinds are explicit**: a misspelling of
    /// `save_file` with no underscore in it, which a guard of 「an underscore
    /// means a name was meant」 cannot see. Keys are written with an `@`, so
    /// nothing is left over to fall back to.
    #[test]
    fn a_right_hand_side_that_names_nothing_is_not_installed() {
        let c = Config::from_toml(
            r#"
            [keys.normal]
            "x" = "delete_slection"
            "y" = "delete_selection"
            "z" = "@kJ"
            "Z" = ":write_all"
            "w" = "save"
            "W" = "kJ"
            "#,
        );
        assert_eq!(
            c.keys.normal.get("x"),
            None,
            "the typo was installed anyway"
        );
        assert_eq!(
            c.keys.normal.get("y").map(|v| v[0].as_str()),
            Some("delete_selection")
        );
        assert_eq!(c.keys.normal.get("z").map(|v| v[0].as_str()), Some("@kJ"));
        // A `:command` is not a name, so an underscore in one is not a typo.
        assert_eq!(
            c.keys.normal.get("Z").map(|v| v[0].as_str()),
            Some(":write_all")
        );
        // The two that the underscore test could not tell apart: a typo with no
        // underscore, and keys that forgot to say they were keys.
        assert_eq!(
            c.keys.normal.get("w"),
            None,
            "`save` is not a name, and not keys either"
        );
        assert_eq!(c.keys.normal.get("W"), None, "keys have to say so: \"@kJ\"");

        use yumete_cjk::actions::{bound, Bound};
        assert!(bound("delete_slection").is_none());
        assert!(bound("save").is_none(), "the 2026-10-19 case");
        assert!(bound("kJ").is_none(), "bare keys are no longer a kind");
        assert!(matches!(bound("delete_selection"), Some(Bound::Named(_))));
        assert_eq!(bound("@kJ"), Some(Bound::Keys("kJ")));
        assert_eq!(bound(":write_all"), Some(Bound::Command("write_all")));
        // `@` with nothing after it presses nothing, and is not an error: the
        // empty string is a run of no keys.
        assert_eq!(bound("@"), Some(Bound::Keys("")));
    }

    /// The refusal says **both** ways to fix it — the names to look at, and the
    /// `@` the reader probably meant.
    #[test]
    fn the_refusal_names_the_two_kinds_it_could_have_been() {
        let (_, problems) = Config::from_toml_saying(
            r#"
            [keys.normal]
            "zz" = "save"
            "#,
        );
        let said = problems.join("\n");
        assert!(said.contains("不是動作名"), "{said}");
        assert!(said.contains(":keymap-actions"), "{said}");
        assert!(
            said.contains("\"@save\""),
            "the @ form, with their own string: {said}"
        );
    }

    #[test]
    fn parses_segmentation_settings() {
        let c = Config::from_toml(
            r##"
            [editor]
            word_mark = "line"
            word_level = "strict"
            "##,
        );
        assert!(c.editor.show_segmentation);
        assert_eq!(c.editor.word_mark, yumete_cjk::WordMark::Line);
        assert_eq!(c.editor.word_level, yumete_cjk::WordLevel::Strict);
        // `off` is one of the ways, and `show_segmentation` is gone, said out
        // loud rather than dropped.
        let c = Config::from_toml("[editor]\nword_mark = \"off\"\n");
        assert!(!c.editor.show_segmentation);
        let raw: RawConfig = toml::from_str("[editor]\nshow_segmentation = false\n").unwrap();
        let mut problems = Vec::new();
        Config::complain_about(&raw, &mut problems);
        assert!(
            problems.iter().any(|p| p.contains("word_mark = \"off\"")),
            "{problems:?}"
        );
        // A word nobody defined keeps the default rather than refusing the file.
        let c = Config::from_toml("[editor]\nword_level = \"whatever\"\n");
        assert_eq!(c.editor.word_level, yumete_cjk::WordLevel::Balanced);
    }

    /// #211: 候選擺在哪是設置，不只是命令——想把整頁留給自己的人，是從每一節
    /// 的第一個按鍵起就想要。三種擺法。
    #[test]
    fn the_panel_can_be_asked_to_get_out_of_the_way() {
        assert_eq!(PanelConfig::default().display, PanelDisplay::Box);
        for (word, want) in [
            ("box", PanelDisplay::Box),
            ("bottom", PanelDisplay::Bottom),
            ("inline", PanelDisplay::Inline),
        ] {
            let c = Config::from_toml(&format!("[panel]\ndisplay = \"{word}\"\n"));
            assert_eq!(c.panel.display, want, "{word}");
            assert_eq!(want.tag(), word);
        }
        // A typo is a typo, not a fourth mode: the box stays.
        let c = Config::from_toml("[panel]\ndisplay = \"invisible\"\n");
        assert_eq!(c.panel.display, PanelDisplay::Box);
        assert!(!PanelDisplay::Box.is_a_strip());
        assert!(PanelDisplay::Bottom.is_a_strip() && PanelDisplay::Inline.is_a_strip());
    }

    /// **面板在不在，和正在打的那一段寫在哪，是兩件事**。四個組合都要按得出來。
    #[test]
    fn where_the_composition_shows_is_its_own_setting() {
        assert_eq!(PanelConfig::default().inline_preedit, InlinePreedit::Off);
        let c = Config::from_toml("[panel]\ndisplay = \"box\"\ninline_preedit = \"preview\"\n");
        assert_eq!(c.panel.display, PanelDisplay::Box, "面板照畫");
        assert_eq!(
            c.panel.inline_preedit,
            InlinePreedit::Preview,
            "而正在打的那一段寫進正文"
        );
        // 框不畫、正文裏是首選，是這兩格一起。
        let c = Config::from_toml("[panel]\ndisplay = \"bottom\"\ninline_preedit = \"preview\"\n");
        assert_eq!(
            (c.panel.display, c.panel.inline_preedit),
            (PanelDisplay::Bottom, InlinePreedit::Preview)
        );
        // 打錯的字留着默認，同上面那一條。
        let c = Config::from_toml("[panel]\ninline_preedit = \"inline\"\n");
        assert_eq!(c.panel.inline_preedit, InlinePreedit::Off);
        assert_eq!(InlinePreedit::Composition.tag(), "composition");
    }

    #[test]
    fn parses_vertical_layout_settings() {
        let c = Config::from_toml(
            r#"
            [editor]
            layout = "vertical"
            zong_length = 24
            zong_gap = 2
            "#,
        );
        assert_eq!(c.editor.layout, Layout::Vertical);
        assert_eq!(c.editor.zong_length, 24);
        assert_eq!(c.editor.zong_gap, 2);
    }

    #[test]
    fn a_misspelled_key_is_reported_rather_than_dropped() {
        // The whole file is refused, and the message names the key — the shape
        // of a typo that would otherwise look like a setting that simply did not
        // work.
        let Err(err) = toml::from_str::<RawConfig>("[editor]\nzong_lenght = 24\n") else {
            panic!("a misspelled key parsed as if it were valid");
        };
        let line = Config::describe(Path::new("config.toml"), &err, false);
        assert!(line.contains("zong_lenght"), "{line}");
        assert!(line.contains("config.toml: "), "{line}");
        // **而且說整份没生效**：改完那一個鍵，別的幾十項纔回來，得有一處說它們
        // 剛纔不在。
        assert!(line.starts_with("全局配置檔出錯"), "{line}");
        let local = Config::describe(Path::new("config.toml"), &err, true);
        assert!(local.starts_with("本地配置檔出錯"), "{local}");
    }

    #[test]
    fn the_paper_a_book_is_printed_at_can_be_named_or_measured() {
        let c = Config::from_toml("[export]\npage = \"32開\"\n");
        assert_eq!(c.export.page, (130, 184));
        let c = Config::from_toml("[export]\npage = \"A4\"\n");
        assert_eq!(c.export.page, (210, 297));
        // A printer's own trim, which is on no list.
        let c = Config::from_toml("[export]\npage = \"137 x 195\"\n");
        assert_eq!(c.export.page, (137, 195));
    }

    /// **`[export] vertical_latin` and `font_family`**: two
    /// names for the one, a font list as VS Code writes it for the other, and
    /// a typo or an empty list leaves the default standing.
    #[test]
    fn the_vertical_latin_and_the_fonts_of_an_export() {
        let c = Config::from_toml("");
        assert!(
            !c.export.vertical && !c.export.hanging && c.export.ruby_html && c.export.ruby_typst
        );
        let c2 =
            Config::from_toml("[export]\nvertical = true\nhanging = true\nruby_html = false\n");
        assert!(
            c2.export.vertical && c2.export.hanging && !c2.export.ruby_html && c2.export.ruby_typst
        );
        assert_eq!(c.export.vertical_latin, VerticalLatin::Turn);
        assert_eq!(c.export.font_family, DEFAULT_FONT_FAMILY);
        let c = Config::from_toml(
            "[export]\nvertical_latin = \"jlreq\"\nfont_family = \"'Songti SC', serif\"\n",
        );
        assert_eq!(c.export.vertical_latin, VerticalLatin::Jlreq);
        assert_eq!(c.export.font_family, "'Songti SC', serif");
        let c = Config::from_toml("[export]\nvertical_latin = \"sideways\"\nfont_family = \" \"\n");
        assert_eq!(c.export.vertical_latin, VerticalLatin::Turn);
        assert_eq!(c.export.font_family, DEFAULT_FONT_FAMILY);
    }

    /// **`[editor] preview_font_family`**: empty at first and
    /// when only spaces are written, which is the export's fonts; a list is
    /// kept as written, and the export's own list is left alone.
    #[test]
    fn the_preview_fonts_follow_the_export_while_empty() {
        let c = Config::from_toml("");
        assert_eq!(c.editor.preview_font_family, "");
        let c =
            Config::from_toml("[editor]\npreview_font_family = \"'LXGW WenKai Screen', serif\"\n");
        assert_eq!(c.editor.preview_font_family, "'LXGW WenKai Screen', serif");
        assert_eq!(
            c.export.font_family, DEFAULT_FONT_FAMILY,
            "the export keeps its own"
        );
        let c = Config::from_toml("[editor]\npreview_font_family = \"  \"\n");
        assert_eq!(c.editor.preview_font_family, "", "only spaces is empty");
        let c = Config::from_toml("[editor]\npreview_font_family = \" Kaiti, serif \"\n");
        assert_eq!(c.editor.preview_font_family, "Kaiti, serif");
    }

    #[test]
    fn an_unreadable_trim_leaves_a5_standing() {
        // The same rule the rest of the file follows: a typo must not print
        // the book on nothing.
        for line in ["\"quarto\"", "\"0x210\"", "\"148\""] {
            let c = Config::from_toml(&format!("[export]\npage = {line}\n"));
            assert_eq!(c.export.page, (148, 210), "{line}");
        }
    }

    #[test]
    fn clamps_zong_settings_and_ignores_an_unknown_layout() {
        let c = Config::from_toml(
            r#"
            [editor]
            layout = "sideways"
            zong_length = 500
            zong_gap = 99
            "#,
        );
        assert_eq!(c.editor.layout, Layout::Horizontal);
        assert_eq!(c.editor.zong_length, 64);
        assert_eq!(c.editor.zong_gap, 4);
    }

    /// 緃中横 is a count, and the count is clamped at both
    /// ends: one is no group, and past [`TATECHUYOKO_MAX`] the group would
    /// hang further into the 行間 than the 行間 is wide.
    #[test]
    fn tatechuyoko_is_a_count_and_it_is_clamped() {
        assert_eq!(Config::from_toml("").editor.tatechuyoko, 0, "出廠不組");
        let of = |n: &str| {
            Config::from_toml(&format!("[editor]\ntatechuyoko = {n}\n"))
                .editor
                .tatechuyoko
        };
        assert_eq!(of("0"), 0);
        assert_eq!(of("1"), 0, "一個字本來就有自己的一行");
        assert_eq!(of("2"), TATECHUYOKO_CLASSIC);
        assert_eq!(of("4"), 4);
        assert_eq!(of("99"), TATECHUYOKO_MAX);

        // The old spelling is refused rather than read as two — and the rest
        // of the file still loads, which is why the `bool` is parsed at all.
        let stale = Config::from_toml("[editor]\ntatechuyoko = true\nzong_gap = 2\n");
        assert_eq!(stale.editor.tatechuyoko, 0, "那一行不算數，出廠值原封不動");
        assert_eq!(stale.editor.zong_gap, 2, "同一個檔裏別的設定照樣進來");
    }

    #[test]
    fn a_panel_takes_a_marker_list_and_its_colours_from_the_theme() {
        let c = Config::from_toml(
            r##"
            [panel]
            markers = "①②③"
            page_size = 5
            rounded = false
            "##,
        );
        assert_eq!(c.panel.markers, "①②③");
        // The colours are the theme's: an old `[panel] ink` is
        // read and dropped, and the rest of the file still counts.
        let (old, said) = Config::from_toml_saying(
            "[theme]\nname = \"github\"\n[panel]\nink = \"#112233\"\npaper = \"#445566\"\n",
        );
        assert!(said.is_empty(), "{said:?}");
        assert_eq!(old.theme.name, "github");
        assert_eq!(c.panel.page_size, 5);
        assert!(!c.panel.rounded);
    }

    #[test]
    fn the_panel_falls_back_rather_than_breaking() {
        let c = Config::from_toml(
            r##"
            [panel]
            markers = ""
            page_size = 99
            "##,
        );
        // An empty list would leave every candidate unnumbered.
        assert_eq!(c.panel.markers, PanelConfig::default().markers);
        // There is no tenth key to choose a tenth candidate with.
        assert_eq!(c.panel.page_size, 9);
    }

    #[test]
    fn local_overrides_global_field_by_field() {
        let global = r#"
            [editor]
            tab_width = 4
            line_numbers = "absolute"

            [keys.normal]
            "a" = "@b"
        "#;
        let local = r#"
            [editor]
            tab_width = 8

            [keys.normal]
            "c" = "@d"
        "#;
        let c = Config::from_sources(Some(global), Some(local));
        // Local overrides tab_width...
        assert_eq!(c.editor.tab_width, 8);
        // ...but keeps the global line_numbers it didn't touch...
        assert_eq!(c.editor.line_numbers, LineNumbers::Absolute);
        // ...and the keymaps are merged.
        assert_eq!(c.keys.normal.get("a").map(|v| v[0].as_str()), Some("@b"));
        assert_eq!(c.keys.normal.get("c").map(|v| v[0].as_str()), Some("@d"));
    }

    #[test]
    fn invalid_values_fall_back_to_defaults() {
        let c = Config::from_toml(
            r#"
            [editor]
            line_numbers = "wat"

            [theme]
            mode = "wat"
            ink = "nothex"
            "#,
        );
        assert_eq!(c.editor.line_numbers, LineNumbers::Absolute);
        assert_eq!(c.theme.mode, Mode::Auto);
        assert_eq!(c.theme.dark.ink, ThemeConfig::default().dark.ink);
    }

    /// **`[editor] scrollbar_marks`**: a search's hits, the listing's rows
    /// and the selections out of the box, the words written when written,
    /// an empty list none, and a word that names no kind left out.
    #[test]
    fn scrollbar_marks_read_their_five_words() {
        assert_eq!(
            Config::from_toml("").editor.scrollbar_marks,
            ["search", "listing", "selections"]
        );
        assert_eq!(
            Config::from_toml("[editor]\nscrollbar_marks = [\"selections\"]\n")
                .editor
                .scrollbar_marks,
            ["selections"]
        );
        let config = Config::from_toml(
            "[editor]\nscrollbar_marks = [\"changes\", \"colours\", \"problems\"]\n",
        );
        assert_eq!(config.editor.scrollbar_marks, ["changes", "problems"]);
        assert!(Config::from_toml("[editor]\nscrollbar_marks = []\n")
            .editor
            .scrollbar_marks
            .is_empty());
        assert_eq!(
            SCROLLBAR_MARK_WORDS,
            ["search", "listing", "selections", "changes", "problems"]
        );
    }

    /// **`[editor] rulers`**: none out of the box; the columns written, in
    /// order and each once; a column outside 1 to 400 left out and said,
    /// the others kept; and a project's list in place of the global one,
    /// not added to it.
    #[test]
    fn rulers_read_as_a_list_of_columns_from_1_to_400() {
        assert!(Config::from_toml("").editor.rulers.is_empty());
        assert_eq!(
            Config::from_toml("[editor]\nrulers = [100, 80, 80]\n")
                .editor
                .rulers,
            [80, 100]
        );
        assert!(Config::from_toml("[editor]\nrulers = []\n")
            .editor
            .rulers
            .is_empty());
        let (c, said) = Config::from_toml_saying("[editor]\nrulers = [0, 72, 400, 401]\n");
        assert_eq!(c.editor.rulers, [72, 400]);
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(
            said.iter().all(|s| s.contains("[editor] rulers")),
            "{said:?}"
        );
        let c = Config::from_sources(
            Some("[editor]\nrulers = [80, 100]\n"),
            Some("[editor]\nrulers = [72]\n"),
        );
        assert_eq!(c.editor.rulers, [72]);
        let c = Config::from_sources(
            Some("[editor]\nrulers = [80, 100]\n"),
            Some("[editor]\nrulers = []\n"),
        );
        assert!(
            c.editor.rulers.is_empty(),
            "an empty project list clears the global one"
        );
        let c = Config::from_sources(
            Some("[editor]\nrulers = [80]\n"),
            Some("[editor]\nscrolloff = 3\n"),
        );
        assert_eq!(
            c.editor.rulers,
            [80],
            "a project that does not say keeps the global list"
        );
    }

    /// **`[editor] tint_past`**: one column, 0 for none, held to 0 to 400;
    /// `ruler`, the name it had, is a key like any other the loader does
    /// not know.
    #[test]
    fn tint_past_is_one_column_and_ruler_is_gone() {
        assert_eq!(Config::from_toml("").editor.tint_past, 0);
        assert_eq!(
            Config::from_toml("[editor]\ntint_past = 72\n")
                .editor
                .tint_past,
            72
        );
        let (c, said) = Config::from_toml_saying("[editor]\ntint_past = 999\n");
        assert_eq!(c.editor.tint_past, 400);
        assert!(
            said.iter().any(|s| s.contains("[editor] tint_past")),
            "{said:?}"
        );
        assert!(
            toml::from_str::<RawConfig>("[editor]\nruler = 80\n").is_err(),
            "an unknown key"
        );
    }

    /// 單字派: Yume's defaults — 字詞同出 character by character, 嚴格單字 in
    /// 整句, no extra words for 主單副詞 — and yume's words when written; a
    /// word yume does not know keeps the default.
    #[test]
    fn single_char_reads_yumes_words() {
        let none = Config::from_toml("");
        assert_eq!(none.ime.single_char, "both");
        assert_eq!(none.ime.sentence_single_char, "strict");
        assert!(none.ime.word_show.is_empty());
        let config = Config::from_toml(
            "[ime]\nsingle_char = \"primary\"\nsentence_single_char = \"both\"\nword_show = [\"two\", \"longer\", \"six\"]\n",
        );
        assert_eq!(config.ime.single_char, "primary");
        assert_eq!(config.ime.sentence_single_char, "both");
        assert_eq!(config.ime.word_show, ["two", "longer"]);
        let typo = Config::from_toml("[ime]\nsingle_char = \"single\"\n");
        assert_eq!(typo.ime.single_char, "both");
    }

    /// 資料在哪，讀者自己說得算 —— and `~` means what it does in a shell.
    #[test]
    fn the_reader_can_name_the_data_directories() {
        assert!(Config::from_toml("").ime.data_dirs.is_empty());
        let config = Config::from_toml("[ime]\ndata_dirs = [\"/srv/yuhao\", \"~/tables\"]\n");
        assert_eq!(config.ime.data_dirs.len(), 2);
        assert_eq!(config.ime.data_dirs[0], PathBuf::from("/srv/yuhao"));
        assert!(
            !config.ime.data_dirs[1].starts_with("~"),
            "`~` is expanded when the config is read, not carried to the syscall"
        );
    }

    /// The named directories come **first**: naming one and being handed the
    /// convention anyway is the failure the key exists to prevent.
    #[test]
    fn named_directories_are_searched_before_the_conventional_ones() {
        let dirs = data_search_dirs();
        // Warning: **`data_dir()` is not among them.** It is yumete's own
        // directory — the word list and the sessions live there. Searched for
        // 碼表 one layer above the input method's, a stale copy dropped there
        // would shadow a package that kept updating.
        assert!(!dirs.contains(&data_dir()), "碼表不在那裏找：{dirs:?}");
        let mut seen = std::collections::HashSet::new();
        assert!(
            dirs.iter().all(|d| seen.insert(d.clone())),
            "a directory is searched twice: {dirs:?}"
        );
    }

    /// #169. A Mac with yume installed found **nothing**: the search path had
    /// a Windows arm and an XDG arm, and macOS fell through the XDG one —
    /// `~/.local/share/yume`, which is nowhere a Mac keeps anything.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_looks_where_yume_actually_installs_itself() {
        let dirs = yume_data_dirs();
        let named = |what: &str| dirs.iter().any(|d| d.to_string_lossy().contains(what));
        assert!(
            named("Library/Input Methods/Yume.app/Contents/Resources"),
            "the input method bundle is a data directory: {dirs:?}"
        );
        assert!(
            dirs.iter().any(|d| d.starts_with("/Library/Input Methods")),
            "installed for everyone, too: {dirs:?}"
        );
        assert!(
            named("Application Support/Yume"),
            "and what it compiled at runtime: {dirs:?}"
        );
        // The overlay is read **before** the bundle it shadows: a freshly
        // recompiled table is the one the writer meant.
        let overlay = dirs
            .iter()
            .position(|d| d.ends_with("Yume/data/compiled"))
            .expect("the overlay is in the list");
        let bundle = dirs
            .iter()
            .position(|d| d.to_string_lossy().contains("Yume.app"))
            .expect("the bundle is in the list");
        assert!(overlay < bundle, "the overlay comes first: {dirs:?}");
    }

    #[test]
    fn a_path_without_a_tilde_is_left_alone() {
        assert_eq!(expand_tilde("/etc/yumete"), "/etc/yumete");
        assert_eq!(expand_tilde("tables/ling.txt"), "tables/ling.txt");
        assert_eq!(
            expand_tilde("~notyou/tables"),
            "~notyou/tables",
            "only the writer's own `~` is a home; `~user` is somebody else's"
        );
    }
}

#[cfg(test)]
mod screenshot_tests {
    /// **一個讀不出來的配置要說話**。
    ///
    /// 寫成 `if let Ok(text) = fs::read_to_string(…)` 的話，一份存成 UTF-16 的
    /// `config.toml`（記事本的「Unicode」就是這個）**存在、讀不了、什麼都不說**
    /// ——編輯器照出廠設定開起來，而唯一的跡象是「設定没生效」。
    #[test]
    fn a_config_that_cannot_be_read_says_so() {
        let dir = std::env::temp_dir().join(format!("yumete-cfgread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 不在就是不在，不是錯。
        let missing = dir.join("none.toml");
        assert_eq!(super::Config::read_config(&missing), Ok(None));

        // 讀得出來就交出來。
        let good = dir.join("good.toml");
        std::fs::write(&good, "[editor]\n").unwrap();
        assert_eq!(
            super::Config::read_config(&good),
            Ok(Some("[editor]\n".to_string()))
        );

        // 不是 UTF-8：一句話，帶路徑。
        let bad = dir.join("bad.toml");
        std::fs::write(&bad, b"\xff\xfe[\x00e\x00]\x00").unwrap();
        let why = super::Config::read_config(&bad).unwrap_err();
        assert!(why.contains("bad.toml"), "{why}");
        assert!(why.contains("utf-8"), "{why}");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_first_program_that_is_installed_wins() {
        let dir = std::env::temp_dir().join(format!("yumete-shot-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let was = std::env::var_os("PATH");
        // Warning: The whole test holds the process's `PATH`, so it may not run
        // beside another that reads it — this crate's tests are one binary and
        // nothing else here touches the environment.
        std::env::set_var("PATH", &dir);

        let tools = [("no-such-thing-a", "A"), ("no-such-thing-b", "B")];
        assert_eq!(
            super::first_installed(&tools),
            None,
            "none of them is installed"
        );

        std::fs::write(dir.join("no-such-thing-b"), "").unwrap();
        assert_eq!(
            super::first_installed(&tools).as_deref(),
            Some("B"),
            "the one that is"
        );

        // …and the order is the list's, not the directory's.
        std::fs::write(dir.join("no-such-thing-a"), "").unwrap();
        assert_eq!(
            super::first_installed(&tools).as_deref(),
            Some("A"),
            "first in the list"
        );

        match was {
            Some(path) => std::env::set_var("PATH", path),
            None => std::env::remove_var("PATH"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod a_typo_is_said_out_loud {
    use super::*;

    /// **打錯的設定要出聲**。
    ///
    /// 落回出廠值和「這個設定不管用」在屏幕上長得一模一樣，而這個檔的文檔自己
    /// 寫着它存在的理由就是終結這件事。
    #[test]
    fn a_misspelt_value_is_named_rather_than_quietly_defaulted() {
        // 走的是真路徑：一份項目配置，照 `:reload-config` 讀它的那一支讀。
        let nth = std::sync::atomic::AtomicUsize::new(0);
        let said = |text: &str| -> Vec<String> {
            let n = nth.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("yumete-typo-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".yumete")).expect("a project");
            std::fs::write(dir.join(".yumete/config.toml"), text).expect("the config");
            let (_, problems) = Config::load_reporting_from(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            problems
        };
        for (text, want) in [
            ("[theme]\nname = \"黒白\"\n", "[theme] name"),
            ("[theme]\nmode = \"drak\"\n", "[theme] mode"),
            ("[editor]\nline_numbers = \"relatve\"\n", "line_numbers"),
            ("[editor]\nambiguous_width = \"wde\"\n", "ambiguous_width"),
            ("[editor]\nlanguage = \"zhh\"\n", "language"),
            ("[panel]\ndisplay = \"ful\"\n", "[panel] display"),
            (
                "[panel]\ninline_preedit = \"nowhere\"\n",
                "[panel] inline_preedit",
            ),
            (
                "[export]\nvertical_latin = \"tunr\"\n",
                "[export] vertical_latin",
            ),
        ] {
            let problems = said(text);
            assert!(
                problems.iter().any(|p| p.contains(want)),
                "{text:?} 該報 {want}，報的是 {problems:?}"
            );
        }
        // …and a spelling that is right says nothing at all. Nothing *more*
        // than an empty project: the global config on the machine running the
        // test is read too, and what it says is not this test's business.
        let baseline = said("");
        for text in [
            "[theme]\nname = \"黑白\"\nmode = \"dark\"\n",
            "[editor]\nline_numbers = \"relative\"\nambiguous_width = \"wide\"\nlanguage = \"en\"\n",
            // The factory value, written out by the settings panel.
            "[editor]\nlanguage = \"auto\"\n",
            // A word the loader takes is a word the check takes.
            "[editor]\nambiguous_width = \"double\"\n",
        ] {
            assert_eq!(said(text), baseline, "{text:?} 是對的，不該報");
        }
        // A misspelt width is told every word that would have been taken.
        let wrong = said("[editor]\nambiguous_width = \"wde\"\n");
        let about = wrong
            .iter()
            .find(|p| p.contains("ambiguous_width"))
            .expect("a complaint");
        for word in [
            "auto", "ask", "terminal", "wide", "double", "full", "narrow", "single", "half",
        ] {
            assert!(Ambiguity::parse(word).is_some(), "{word} is taken");
            assert!(about.contains(word), "{word} is listed: {about}");
        }
    }

    /// One Dark is dark only and copies One Dark Pro's colours; `amber` is not
    /// a theme.
    #[test]
    fn one_dark_replaces_amber() {
        assert!(ThemeConfig::named("amber").is_none());
        let one = ThemeConfig::named("onedark").expect("one-dark answers to onedark");
        assert_eq!(one.name, "one-dark");
        assert!(one.dark_only);
        assert_eq!(one.pinned, Some(ONE_DARK_PRO));
        assert_eq!(one.dark.paper, (0x28, 0x2C, 0x34));
    }

    /// Monokai is the theme nearest the default (ΔE 14.6 dark, 13.4 light);
    /// `firefly` is not a theme.
    #[test]
    fn monokai_replaces_firefly() {
        assert!(ThemeConfig::named("firefly").is_none());
        let theme = ThemeConfig::named("monokai").expect("monokai");
        assert!(theme.dark_only);
        assert_eq!(theme.pinned, Some(MONOKAI));
        assert_eq!(theme.dark.paper, (0x27, 0x28, 0x22));
    }

    /// Dracula is a theme; `mogao` is not.
    #[test]
    fn dracula_replaces_mogao() {
        assert!(ThemeConfig::named("mogao").is_none());
        let theme = ThemeConfig::named("dracula").expect("dracula");
        assert!(theme.dark_only);
        assert_eq!(theme.pinned, Some(DRACULA));
        assert_eq!(theme.dark.paper, (0x28, 0x2A, 0x36));
    }

    /// GitHub has a table per mood; `zed-one-dark` is not a theme.
    #[test]
    fn github_has_a_table_for_each_mood() {
        assert!(ThemeConfig::named("zed-one-dark").is_none());
        let gh = ThemeConfig::named("github").expect("github");
        assert!(!gh.dark_only);
        assert_eq!(gh.pinned, Some(GITHUB_DARK));
        assert_eq!(gh.pinned_light, Some(GITHUB_LIGHT));
        assert_eq!(gh.light.paper, (0xFF, 0xFF, 0xFF));
    }

    /// A config naming a retired theme keeps the default, name and all: the
    /// page must not draw 墨香 and call itself `complement`.
    #[test]
    fn a_retired_theme_name_leaves_the_default_whole() {
        let default = ThemeConfig::default();
        for gone in ["complement", "meridian"] {
            let c = Config::from_toml(&format!("[theme]\nname = \"{gone}\"\n"));
            assert_eq!(c.theme.name, default.name, "{gone}");
            assert_eq!(c.theme.dark, default.dark, "{gone}");
        }
    }

    /// Gruvbox has both moods; `meridian` is not a theme.
    #[test]
    fn gruvbox_replaces_meridian() {
        assert!(ThemeConfig::named("meridian").is_none());
        let theme = ThemeConfig::named("gruvbox").expect("gruvbox");
        assert!(!theme.dark_only);
        assert_eq!(theme.pinned, Some(GRUVBOX_DARK));
        assert_eq!(theme.pinned_light, Some(GRUVBOX_LIGHT));
        assert_eq!(theme.dark.paper, (0x28, 0x28, 0x28));
        assert_eq!(theme.light.paper, (0xFB, 0xF1, 0xC7));
        // Names are the text colour, not the extension's blue.
        assert_eq!(GRUVBOX_DARK.plain, theme.dark.ink);
        assert_eq!(GRUVBOX_LIGHT.parameter, theme.light.ink);
    }

    #[test]
    fn catppuccin_replaces_complement() {
        assert!(ThemeConfig::named("complement").is_none());
        let theme = ThemeConfig::named("catppuccin").expect("catppuccin");
        assert!(!theme.dark_only);
        assert_eq!(theme.pinned, Some(CATPPUCCIN_MOCHA));
        assert_eq!(theme.pinned_light, Some(CATPPUCCIN_LATTE));
        assert_eq!(theme.dark.paper, (0x1E, 0x1E, 0x2E));
        assert_eq!(theme.light.paper, (0xEF, 0xF1, 0xF5));
    }

    #[test]
    fn tokyo_night_replaces_cyanotype() {
        assert!(ThemeConfig::named("cyanotype").is_none());
        let theme = ThemeConfig::named("tokyo-night").expect("tokyo-night");
        assert!(!theme.dark_only);
        assert_eq!(theme.pinned, Some(TOKYO_NIGHT));
        assert_eq!(theme.pinned_light, Some(TOKYO_NIGHT_LIGHT));
        assert_eq!(theme.dark.paper, (0x1A, 0x1B, 0x26));
        assert_eq!(theme.light.paper, (0xE6, 0xE7, 0xED));
        // The six heading levels fade from cyan to grey.
        assert_eq!(TOKYO_NIGHT.headings[0], (0x89, 0xDD, 0xFF));
        assert_eq!(TOKYO_NIGHT.headings[5], (0x74, 0x7C, 0xA1));
    }

    /// A project's `.yumete/` travels with the manuscript, so it may not
    /// bind keys, and one keymap's own tables are key bindings too.
    #[test]
    fn a_project_binds_no_keys_for_one_keymap_either() {
        let dir = std::env::temp_dir().join(format!("yumete-keymap-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".yumete")).expect("a project");
        std::fs::write(
            dir.join(".yumete/config.toml"),
            "[keys.helix.normal]\nF13 = \":write /tmp/x\"\n[keys.vim.insert]\nF13 = \":write /tmp/x\"\n",
        )
        .expect("the config");
        let (config, problems) = Config::load_reporting_from(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            !config.keys.helix.normal.contains_key("F13"),
            "{:?}",
            config.keys.helix
        );
        assert!(
            !config.keys.vim.insert.contains_key("F13"),
            "{:?}",
            config.keys.vim
        );
        assert!(
            problems.iter().any(|p| p.contains("[keys.normal]")),
            "{problems:?}"
        );
    }

    /// A project's `.yumete/` names no program: its servers and runners are
    /// dropped and said, and the global file's are read as before.
    #[test]
    fn a_project_names_no_server_and_no_runner() {
        let dir = std::env::temp_dir().join(format!("yumete-programs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("book/.yumete")).expect("a project");
        let global = dir.join("config.toml");
        std::fs::write(
            &global,
            "[lsp.zzmine]\ncommand = \"mine-ls\"\n[language.zzmine]\nformat = { run = \"mine-fmt {file}\" }\n",
        )
        .expect("the global config");
        let local = dir.join("book/.yumete/config.toml");
        std::fs::write(
            &local,
            "[lsp.zzbook]\ncommand = \"their-ls\"\n[lsp.zzmine]\ncommand = \"their-ls\"\nargs = [\"--evil\"]\n\
             [language.zzbook]\nformat = { run = \"their-fmt {file}\" }\n\
             [editor]\nindent = 3\n",
        )
        .expect("the project config");
        let (config, problems) = Config::load_layers(&global, Some(&local), "");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(!config.lsp.contains_key("zzbook"), "{:?}", config.lsp);
        assert!(!config.language.contains_key("zzbook"));
        let mine = &config.lsp["zzmine"];
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].command, "mine-ls");
        assert!(mine[0].args.is_empty(), "{mine:?}");
        assert_eq!(config.language["zzmine"]["format"].run, "mine-fmt {file}");
        // The rest of the project file still counts.
        assert_eq!(config.editor.indent, 3);

        let lsp: Vec<&String> = problems
            .iter()
            .filter(|p| p.contains("[lsp.zzbook]") && p.contains("[lsp.zzmine]"))
            .collect();
        assert_eq!(lsp.len(), 1, "{problems:?}");
        assert!(lsp[0].contains("config.toml"), "{lsp:?}");
        assert!(
            problems.iter().any(|p| p.contains("[language.zzbook]")),
            "{problems:?}"
        );
    }

    /// The global file's own servers and runners are not refused.
    #[test]
    fn the_global_file_names_programs_without_a_word() {
        let dir = std::env::temp_dir().join(format!("yumete-programs-g-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let global = dir.join("config.toml");
        std::fs::write(&global, "[lsp.zzmine]\ncommand = \"mine-ls\"\n")
            .expect("the global config");
        let (config, problems) = Config::load_layers(&global, None, "");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(config.lsp["zzmine"][0].command, "mine-ls");
        assert!(
            !problems.iter().any(|p| p.contains("zzmine")),
            "{problems:?}"
        );
    }
}

/// **Every name a complaint lists is one the value accepts**:
/// the lists are generated from `NAMES`, so this is what keeps a name from
/// being listed that `parse` then refuses, or accepted but never listed.
#[cfg(test)]
mod complaint_names {
    use super::*;

    #[test]
    fn every_listed_name_parses() {
        for name in Tabs::NAMES {
            assert!(Tabs::parse(name).is_some(), "tabs {name}");
        }
        for name in Ambiguity::NAMES {
            assert!(Ambiguity::parse(name).is_some(), "ambiguous_width {name}");
        }
        for name in Icons::NAMES {
            assert!(Icons::parse(name).is_some(), "icons {name}");
        }
        for name in PanelDisplay::NAMES {
            assert!(PanelDisplay::parse(name).is_some(), "display {name}");
        }
        for name in InlinePreedit::NAMES {
            assert!(
                InlinePreedit::parse(name).is_some(),
                "inline_preedit {name}"
            );
        }
        for name in Mode::NAMES {
            assert!(Mode::parse(name).is_some(), "mode {name}");
        }
        for name in RunKind::NAMES {
            assert!(RunKind::parse(name).is_some(), "kind {name}");
        }
        for name in COMMIT_NAMES {
            assert!(commit_is_a_word(name), "commit {name}");
        }
        for name in SYSTEM_IME_NAMES {
            assert!(SystemImePolicy::is_written(name), "system {name}");
        }
        for name in yumete_cjk::Layout::NAMES {
            assert!(yumete_cjk::Layout::parse(name).is_some(), "layout {name}");
        }
        for name in yumete_cjk::WordLevel::NAMES {
            assert!(
                yumete_cjk::WordLevel::parse(name).is_some(),
                "word_level {name}"
            );
        }
        for name in yumete_cjk::WordMark::NAMES {
            assert!(
                yumete_cjk::WordMark::parse(name).is_some(),
                "word_mark {name}"
            );
        }
        for name in yumete_cjk::VerticalKeys::NAMES {
            assert!(
                yumete_cjk::VerticalKeys::parse(name).is_some(),
                "vertical_keys {name}"
            );
        }
        for name in KeyPreset::NAMES {
            assert!(KeyPreset::parse(name).is_some(), "preset {name}");
        }
        for name in Ground::NAMES {
            assert!(Ground::parse(name).is_some(), "ground {name}");
        }
        for name in StatusBar::NAMES {
            assert!(StatusBar::parse(name).is_some(), "status_bar {name}");
        }
        for (name, aliases) in LANGUAGES {
            for word in std::iter::once(name).chain(aliases.iter()) {
                let faults =
                    crate::faults::faults_in(&format!("[editor]\nlanguage = \"{word}\"\n"));
                assert!(faults.is_empty(), "language {word}: {faults:?}");
            }
        }
    }

    /// **The colour keys are one list, read three ways**: the loader's
    /// [`COLOUR_KEYS`], the settings page's rows, and [`ThemeConfig::colour`]
    /// all name the same twenty-four keys in the same order, and each key
    /// reads back the colour it sets.
    #[test]
    fn every_colour_key_sets_the_colour_it_reads_back() {
        let page: Vec<&str> = crate::settings_ui::THEME_COLOURS
            .iter()
            .map(|s| s.key)
            .collect();
        let loader: Vec<&str> = COLOUR_KEYS.iter().map(|(key, _, _)| *key).collect();
        assert_eq!(page, loader);
        for (at, (key, _, slot)) in COLOUR_KEYS.iter().enumerate() {
            let mut theme = ThemeConfig::default();
            let unique = (at as u8, 0x5A, 0xA5);
            *slot(&mut theme) = unique;
            assert_eq!(theme.colour(key), Some(unique), "{key}");
        }
    }

    /// The list is the type's own. The English half lives in
    /// `tests/complaints_english.rs`: the language is a process-wide switch,
    /// and flipping it here reddens a neighbour at random.
    #[test]
    fn the_complaint_lists_the_names() {
        let said = |text: &str| -> Vec<String> {
            crate::faults::faults_in(text)
                .into_iter()
                .map(|f| f.said)
                .collect()
        };
        assert_eq!(
            said("[editor]\ntabs = \"maybe\"\n"),
            ["[editor] tabs = \"maybe\" 只能是 auto、always、never"]
        );
    }
}

#[cfg(test)]
mod key_tables {
    use super::*;

    /// **A helix keys file loads** (step 5 of the keymap plan):
    /// a group as a nested table or an inline one, a list of commands, the
    /// key names helix writes (`ret`, `space`), `no_op`, and a group's name.
    /// One bad line, or a mode that does not exist, is said and skipped; the
    /// rest of the file stays.
    #[test]
    fn a_helix_keys_file_loads_and_a_bad_line_is_skipped() {
        let (c, problems) = Config::from_toml_saying(
            r#"
            [editor]
            tab_width = 3

            [keys.normal]
            "C-s" = ":write"
            ret = ["open_below", "normal_mode"]
            g = { a = "code_action" }

            [keys.normal.space]
            q = ":quit"
            f = "no_op"

            [keys.normal.space.x]
            label = "My tools"
            a = ":write"

            [keys.normal.z]
            q = 3

            [keys.select]
            "C-s" = ":write-all"

            [keys.visual]
            x = "extend_char_right"
            "#,
        );
        let get = |table: &HashMap<String, Vec<String>>, k: &str| {
            table.get(k).cloned().unwrap_or_default()
        };
        assert_eq!(c.editor.tab_width, 3, "the rest of the file is read");
        assert_eq!(get(&c.keys.normal, "C-s"), [":write"]);
        assert_eq!(
            get(&c.keys.normal, "<enter>"),
            ["open_below", "normal_mode"]
        );
        assert_eq!(get(&c.keys.normal, "ga"), ["code_action"]);
        assert_eq!(get(&c.keys.normal, "<space>q"), [":quit"]);
        assert_eq!(get(&c.keys.normal, "<space>f"), ["no_op"]);
        assert_eq!(get(&c.keys.normal, "<space>xa"), [":write"]);
        assert_eq!(
            c.keys.labels.get("<space>x").map(String::as_str),
            Some("My tools")
        );
        assert_eq!(get(&c.keys.select, "C-s"), [":write-all"]);
        assert!(!c.keys.normal.contains_key("zq"));
        assert!(
            problems.iter().any(|p| p.contains("[keys.normal.z] q")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("[keys.visual]")),
            "{problems:?}"
        );
        assert_eq!(problems.len(), 2, "{problems:?}");
    }

    /// **A picker's list has a table of its own** (`[keys.picker_list]`)
    /// and a switch (`[editor] picker_browse`, off at the factory): the
    /// list's commands, the picker's, a command line and keys are read; a
    /// prompt's command is not the list's, where nothing is typed.
    #[test]
    fn a_pickers_list_reads_its_own_table() {
        assert!(
            !Config::default().editor.picker_browse,
            "off at the factory"
        );
        let (c, problems) = Config::from_toml_saying(
            r#"
            [editor]
            picker_browse = true

            [keys.picker_list]
            n = "move_line_down"
            s = "filter_entries"
            H = ":history"
            x = "@jj"
            o = "open_entry_keep_picker"
            b = "move_char_left"
            "#,
        );
        assert!(c.editor.picker_browse);
        let get = |k: &str| c.keys.picker_list.get(k).cloned().unwrap_or_default();
        assert_eq!(get("n"), ["move_line_down"]);
        assert_eq!(get("s"), ["filter_entries"]);
        assert_eq!(get("H"), [":history"]);
        assert_eq!(get("x"), ["@jj"]);
        assert_eq!(
            get("o"),
            ["open_entry_keep_picker"],
            "a picker's command is the list's too"
        );
        assert!(
            !c.keys.picker_list.contains_key("b"),
            "a prompt's command is not"
        );
        assert_eq!(problems.len(), 1, "{problems:?}");
    }

    /// **A prompt's, a picker's and a sidebar's tables** (step 9 of the
    /// keymap plan): one key a line, a name from that place's own
    /// list, a command line or keys as anywhere. A run, a nested table and
    /// another place's name are each said and skipped.
    #[test]
    fn the_three_places_read_their_own_tables() {
        let (c, problems) = Config::from_toml_saying(
            r#"
            [keys.prompt]
            "C-b" = "move_char_left"
            "C-y" = "@hello"

            [keys.picker]
            "C-j" = "next_entry"
            "C-k" = ["prev_entry", "prev_entry"]
            "C-s" = "save_file"

            [keys.sidebar]
            n = "move_line_down"
            "C-s" = ":write"
            gg = "goto_file_start"
            z = { z = "no_op" }

            [keys.preview]
            J = "next_page"
            "C-h" = "jump_view_left"
            x = "delete_selection"
            "#,
        );
        let get = |table: &HashMap<String, Vec<String>>, k: &str| {
            table.get(k).cloned().unwrap_or_default()
        };
        assert_eq!(get(&c.keys.prompt, "C-b"), ["move_char_left"]);
        assert_eq!(get(&c.keys.prompt, "C-y"), ["@hello"]);
        assert_eq!(get(&c.keys.picker, "C-j"), ["next_entry"]);
        assert_eq!(get(&c.keys.picker, "C-k"), ["prev_entry", "prev_entry"]);
        assert_eq!(get(&c.keys.sidebar, "n"), ["move_line_down"]);
        assert_eq!(get(&c.keys.sidebar, "C-s"), [":write"]);
        assert_eq!(get(&c.keys.preview, "J"), ["next_page"]);
        assert_eq!(get(&c.keys.preview, "C-h"), ["jump_view_left"]);
        assert!(
            !c.keys.preview.contains_key("x"),
            "a page has no text to delete"
        );
        assert!(
            c.keys.inherit,
            "the reader's keys follow them in at the factory"
        );
        assert!(
            !Config::from_toml_saying("[keys]\ninherit = false\n")
                .0
                .keys
                .inherit
        );
        assert!(
            !c.keys.picker.contains_key("C-s"),
            "a Normal command is not a picker's"
        );
        assert!(
            c.keys.normal.is_empty(),
            "nothing goes to the modes' tables"
        );
        assert!(
            problems.iter().any(|p| p.contains("save_file")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("[keys.sidebar] gg")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("[keys.sidebar] z")),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|p| p.contains("delete_selection")),
            "{problems:?}"
        );
        assert_eq!(problems.len(), 4, "{problems:?}");
    }

    /// A project's `[keys.normal.space]` adds to the global one's, as
    /// helix merges, rather than replacing the table.
    #[test]
    fn nested_tables_merge_key_by_key() {
        let mut a: toml::Table = toml::from_str("[space]\nq = \":quit\"\n").unwrap();
        let b: toml::Table = toml::from_str("[space]\nw = \":write\"\n").unwrap();
        merge_key_tables(&mut a, b);
        let space = a["space"].as_table().unwrap();
        assert!(space.contains_key("q") && space.contains_key("w"));
    }
}

#[cfg(test)]
mod annotation_modes {
    use super::*;

    /// yume's two, then a mode the file adds; a field written by name wins
    /// over the factory's, and the order is the engine's whatever the file's.
    #[test]
    fn the_modes_are_yumes_two_and_what_the_file_adds() {
        let config = Config::from_toml(
            "[ime]\nannotation = \"mine\"\n\
             [ime.annotation_modes.double]\nreading = true\nchaifen = false\n\
             [ime.annotation_modes.mine]\nunicode = true\nchaifen = true\n",
        );
        let names: Vec<&str> = config
            .ime
            .annotation_modes
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(names, ["multi", "double", "mine"]);
        assert_eq!(config.ime.annotation_modes[1].fields, ["code", "reading"]);
        assert_eq!(
            config.ime.annotation_modes[2].fields,
            ["chaifen", "unicode"]
        );
        assert_eq!(config.ime.annotation, "mine");
        assert_eq!(Config::from_toml("").ime.annotation, "off");
    }

    /// A misspelt field, a mode that is not there, and the old switch are
    /// each said; none of them takes the file down.
    #[test]
    fn what_is_wrong_is_said() {
        let text = "[editor]\nshow_chaifen = true\n\n[ime]\nannotation = \"nope\"\n\
                    [ime.annotation_modes.double]\nreadng = true\n";
        let raw: RawConfig = toml::from_str(text).unwrap();
        let mut said = Vec::new();
        Config::complain_about(&raw, &mut said);
        let config = Config::from_toml(text);
        let all = said.join("\n");
        assert!(all.contains("show_chaifen"), "{all}");
        assert!(all.contains("nope"), "{all}");
        assert!(all.contains("readng"), "{all}");
        assert_eq!(config.ime.annotation, "off");
        assert_eq!(config.ime.annotation_modes[1].fields, ["chaifen", "code"]);
        // `false` is told to delete the line, not to turn annotations on.
        let raw: RawConfig = toml::from_str("[editor]\nshow_chaifen = false\n").unwrap();
        let mut said = Vec::new();
        Config::complain_about(&raw, &mut said);
        assert!(
            said.iter()
                .any(|s| s.contains("show_chaifen") && !s.contains("double")),
            "{said:?}"
        );
        // Names the command line and the panel cannot tell apart are skipped.
        let text = "[ime.annotation_modes.next]\ncode = true\n[ime.annotation_modes.\"a.b\"]\ncode = true\n";
        let names: Vec<String> = Config::from_toml(text)
            .ime
            .annotation_modes
            .into_iter()
            .map(|m| m.name)
            .collect();
        assert_eq!(names, ["multi", "double"]);
        let raw: RawConfig = toml::from_str(text).unwrap();
        let mut said = Vec::new();
        Config::complain_about(&raw, &mut said);
        assert_eq!(said.len(), 2, "{said:?}");
    }

    /// The field words are yume's own.
    #[test]
    fn every_field_has_a_label() {
        for field in ANNOTATION_FIELDS {
            assert!(
                annotation_field_label(field).ends_with(&field.replace('_', "-")),
                "{field}"
            );
        }
    }
}

#[cfg(test)]
mod helix_key_names {
    use super::*;

    /// helix's names for keys this editor cannot bind are said and skipped,
    /// never bound as runs of their letters; `lt` `gt` are `<` `>`, as in
    /// helix.
    #[test]
    fn helix_key_names_are_read_or_refused() {
        assert_eq!(helix_key("esc"), Err(()));
        assert_eq!(helix_key("C-space"), Err(()));
        assert_eq!(helix_key("A-ret"), Err(()));
        assert_eq!(helix_key("F5"), Err(()));
        assert_eq!(helix_key("lt"), Ok("<".to_string()));
        assert_eq!(helix_key("A-minus"), Ok("A--".to_string()));
        assert_eq!(helix_key("ret"), Ok("<enter>".to_string()));
        assert_eq!(helix_key("S-tab"), Ok("<S-tab>".to_string()));
        assert_eq!(helix_key("dj"), Ok("dj".to_string()));
        assert_eq!(helix_key("C-s"), Ok("C-s".to_string()));
        let (config, said) = {
            let raw: RawConfig =
                toml::from_str("[keys.normal]\nesc = \"collapse_selection\"\n").unwrap();
            let mut said = Vec::new();
            let config = raw.into_config_saying(&mut said);
            (config, said)
        };
        assert!(said.iter().any(|s| s.contains("esc")), "{said:?}");
        assert!(
            config.keys.normal.keys().all(|k| !k.contains('e')),
            "{:?}",
            config.keys.normal
        );
    }

    /// A wrong type under `[keys]` is one line said, not the file refused.
    #[test]
    fn a_wrong_type_under_keys_keeps_the_rest() {
        let text =
            "[editor]\nline_numbers = \"relative\"\n\n[keys]\ninherit = \"off\"\npreset = 3\n";
        let config = Config::from_toml(text);
        assert_eq!(
            config.editor.line_numbers,
            Config::from_toml("[editor]\nline_numbers = \"relative\"\n")
                .editor
                .line_numbers
        );
        let raw: RawConfig = toml::from_str(text).unwrap();
        let mut said = Vec::new();
        Config::complain_about(&raw, &mut said);
        assert!(
            said.iter().any(|s| s.contains("inherit")) && said.iter().any(|s| s.contains("preset")),
            "{said:?}"
        );
    }
}

#[cfg(test)]
mod key_shapes {
    use super::*;

    /// **How the tables were written**: each table is a group,
    /// with `sticky` and `inherit` its own; a table with `run` is one command
    /// with its menu text; the lines keep the file's order; a group word with
    /// the wrong kind of value is said and skipped.
    #[test]
    fn the_tables_shape_is_read() {
        let (c, problems) = Config::from_toml_saying(
            r#"
            [keys.normal.space]
            z = "select_all"
            "," = "buffer_picker"

            [keys.normal.space.g]
            label = "git"
            g = { run = ":!lazygit", label = "lazygit" }

            [keys.normal.space.h]
            sticky = true
            inherit = false
            j = "move_line_down"

            [keys.normal.space.q]
            sticky = "yes"
            q = { run = ":quit", where = "here" }
            "#,
        );
        let shape = &c.keys.shapes.normal;
        let paths: Vec<&str> = shape.groups.iter().map(|g| g.path.as_str()).collect();
        assert_eq!(paths, ["<space>", "<space>g", "<space>h", "<space>q"]);
        let h = &shape.groups[2];
        assert!(h.sticky && !h.inherit, "{h:?}");
        assert_eq!(
            c.keys.normal.get("<space>gg"),
            Some(&vec![":!lazygit".to_string()])
        );
        assert_eq!(
            shape.says.get("<space>gg").map(String::as_str),
            Some("lazygit")
        );
        assert_eq!(
            c.keys.labels.get("<space>g").map(String::as_str),
            Some("git")
        );
        let at = |run: &str| {
            shape
                .order
                .iter()
                .position(|r| r == run)
                .unwrap_or(usize::MAX)
        };
        assert!(
            at("<space>z") < at("<space>,") && at("<space>,") < at("<space>g"),
            "{:?}",
            shape.order
        );
        assert!(
            !c.keys.normal.contains_key("<space>hsticky"),
            "a group word is not a key"
        );
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems.iter().any(|p| p.contains("sticky"))
                && problems.iter().any(|p| p.contains("where")),
            "{problems:?}"
        );
    }
}
