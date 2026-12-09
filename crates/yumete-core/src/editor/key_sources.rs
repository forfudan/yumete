//! **A key changed on its way in** — the two hints that an unbound key may
//! give.
//!
//! An unbound key does nothing and says nothing (`on_normal_key`). Two kinds
//! are let through that rule, because the key the reader pressed is not the
//! key that arrived: the terminal or an input method changed it first.
//!
//! - **Option on macOS**: without the terminal's Option-as-Alt setting,
//!   Option and a letter type a symbol (`A-p` arrives as `π`). Said when the
//!   symbol is unbound and the key it came from has an `A-` binding.
//! - **Another input method in Normal mode**: 漢字, kana or hangul arriving
//!   as keys is text an input method committed. Said when `[ime] others`
//!   is off, where it would switch that input method aside.
//!
//! Each is said **once per installation**: a file in the data directory
//! records it, one file each, so hearing one does not silence the other.
//! With nowhere to record it (no data directory, `--private`, a shot) neither
//! is said, so a hint never comes twice and a picture never depends on the
//! machine it is taken on.

use super::Editor;
use crate::input::{Key, Mode};
use crate::say;

/// What the front end knows about the road a key takes to the editor.
/// Both are off by default, so an editor no front end told says neither hint.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeySources {
    /// On macOS, the terminal whose Option key types symbols unless it is
    /// set to send Alt. `None` where Option is not the question.
    pub option_layer: Option<OptionSetting>,
    /// Where `[ime] others = "aside"` would help: macOS or Linux, not over
    /// SSH, with `others` off. Asked when the text arrives, it tells whether
    /// the input method in front is one `others` switches aside, and not
    /// 宇浩, whose own signal stands it down.
    pub other_ime: Option<fn() -> bool>,
}

/// The setting that makes a terminal's Option key send Alt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionSetting {
    /// The terminal is known: its name, and the setting as written in it.
    Named {
        terminal: &'static str,
        setting: &'static str,
    },
    /// It is not: the hint points to the manual.
    Unknown,
}

/// The two records, each a file in the data directory.
const OPTION_RECORD: &str = "option-key-said";
const IME_RECORD: &str = "other-ime-said";

/// Which of the two hints a key would give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeyHint {
    Option,
    Ime,
}

/// **The Option layer of the US and ABC layouts**: what Option (and
/// Shift-Option) with a key types, and the key — as an `A-` binding names it.
/// Read off the layouts with `UCKeyTranslate`; the two are the same.
///
/// Left out: `e`, `i`, `n`, `u` and `` ` ``, dead keys that type nothing
/// alone, and Shift-Option-`` ` ``, which types a plain `` ` ``.
pub(super) const OPTION_LAYER: &[(char, char)] = &[
    ('å', 'a'),
    ('∫', 'b'),
    ('ç', 'c'),
    ('∂', 'd'),
    ('ƒ', 'f'),
    ('©', 'g'),
    ('˙', 'h'),
    ('∆', 'j'),
    ('˚', 'k'),
    ('¬', 'l'),
    ('µ', 'm'),
    ('ø', 'o'),
    ('π', 'p'),
    ('œ', 'q'),
    ('®', 'r'),
    ('ß', 's'),
    ('†', 't'),
    ('√', 'v'),
    ('∑', 'w'),
    ('≈', 'x'),
    ('¥', 'y'),
    ('Ω', 'z'),
    ('º', '0'),
    ('¡', '1'),
    ('™', '2'),
    ('£', '3'),
    ('¢', '4'),
    ('∞', '5'),
    ('§', '6'),
    ('¶', '7'),
    ('•', '8'),
    ('ª', '9'),
    ('–', '-'),
    ('≠', '='),
    ('“', '['),
    ('‘', ']'),
    ('«', '\\'),
    ('…', ';'),
    ('æ', '\''),
    ('≤', ','),
    ('≥', '.'),
    ('÷', '/'),
    ('Å', 'A'),
    ('ı', 'B'),
    ('Ç', 'C'),
    ('Î', 'D'),
    ('´', 'E'),
    ('Ï', 'F'),
    ('˝', 'G'),
    ('Ó', 'H'),
    ('ˆ', 'I'),
    ('Ô', 'J'),
    ('\u{F8FF}', 'K'),
    ('Ò', 'L'),
    ('Â', 'M'),
    ('˜', 'N'),
    ('Ø', 'O'),
    ('∏', 'P'),
    ('Œ', 'Q'),
    ('‰', 'R'),
    ('Í', 'S'),
    ('ˇ', 'T'),
    ('¨', 'U'),
    ('◊', 'V'),
    ('„', 'W'),
    ('˛', 'X'),
    ('Á', 'Y'),
    ('¸', 'Z'),
    ('‚', ')'),
    ('⁄', '!'),
    ('€', '@'),
    ('‹', '#'),
    ('›', '$'),
    ('ﬁ', '%'),
    ('ﬂ', '^'),
    ('‡', '&'),
    ('°', '*'),
    ('·', '('),
    ('—', '_'),
    ('±', '+'),
    ('”', '{'),
    ('’', '}'),
    ('»', '|'),
    ('Ú', ':'),
    ('Æ', '"'),
    ('¯', '<'),
    ('˘', '>'),
    ('¿', '?'),
];

/// The key Option was held with to type `c` on the US and ABC layouts.
pub(super) fn option_key_of(c: char) -> Option<char> {
    OPTION_LAYER
        .iter()
        .find(|(typed, _)| *typed == c)
        .map(|(_, key)| *key)
}

/// 漢字, kana or hangul: text only an input method types.
fn typed_by_an_input_method(c: char) -> bool {
    yumete_cjk::word::is_han(c)
        || matches!(c as u32,
            0x3041..=0x309F      // 平假名
            | 0x30A0..=0x30FF    // 片假名
            | 0x31F0..=0x31FF    // 片假名擴展
            | 0xFF66..=0xFF9D    // 半角片假名
            | 0x1100..=0x11FF    // 諺文字母
            | 0x3131..=0x318E    // 諺文兼容字母
            | 0xAC00..=0xD7A3) // 諺文音節
}

impl Editor {
    /// The front end tells where keys come from (see [`KeySources`]).
    pub fn knows_the_key_sources(&mut self, sources: KeySources) {
        self.key_sources = sources;
    }

    /// **An unbound key arrived in Normal or Select mode**, typed by the
    /// reader with nothing waiting for it: one of the two hints, if it is
    /// one of their keys and the hint has never been said.
    ///
    /// The rest of a burst keeps the hint up: an input method commits 你好 as
    /// two keys, and the second would otherwise clear what the first said.
    pub(super) fn hint_an_unbound_key(&mut self, key: Key) {
        if self.mode != Mode::Normal {
            return;
        }
        let (Key::Char(c) | Key::Alt(c)) = key else {
            return;
        };
        let kind = match (key, option_key_of(c)) {
            (_, Some(_)) if self.key_sources.option_layer.is_some() => KeyHint::Option,
            (Key::Char(_), _)
                if self.key_sources.other_ime.is_some() && typed_by_an_input_method(c) =>
            {
                KeyHint::Ime
            }
            _ => return,
        };
        if let Some((was, mut typed)) = self.key_hint_before.take() {
            if was == kind {
                typed.push(c);
                self.status = self.key_hint_text(kind, &typed);
                self.key_hint_shown = Some((kind, typed));
                return;
            }
        }
        let Some(dir) = self.where_data.clone().filter(|_| self.remembers) else {
            return;
        };
        let file = dir.join(match kind {
            KeyHint::Option => OPTION_RECORD,
            KeyHint::Ime => IME_RECORD,
        });
        if file.exists() {
            return;
        }
        let applies = match kind {
            KeyHint::Option => option_key_of(c).is_some_and(|k| self.binds_alt(k)),
            KeyHint::Ime => self.key_sources.other_ime.is_some_and(|other| other()),
        };
        if !applies {
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        if std::fs::write(&file, "").is_err() {
            return;
        }
        let typed = c.to_string();
        self.status = self.key_hint_text(kind, &typed);
        self.key_hint_shown = Some((kind, typed));
    }

    /// Whether `A-<k>` does something here: in the keymap in force, or bound
    /// by the reader.
    pub(super) fn binds_alt(&self, k: char) -> bool {
        let cx = super::normal::Cx {
            key: Key::Alt(k),
            count: 1,
            operator_count: None,
            continuing_zong: false,
        };
        let typed = format!("{}{k}", yumete_cjk::actions::ALT);
        self.normal_command_for(&cx).is_some()
            || self.aliases().contains_key(&typed)
            || self.root_node(&typed).is_some()
    }

    fn key_hint_text(&self, kind: KeyHint, typed: &str) -> String {
        match (kind, self.key_sources.option_layer) {
            (KeyHint::Ime, _) => say!(
                "ime.other-typed-in-normal",
                typed,
                r#"[ime] others = "aside""#
            ),
            (KeyHint::Option, Some(OptionSetting::Named { terminal, setting })) => {
                say!("keys.option-typed", typed, setting, terminal)
            }
            (KeyHint::Option, _) => say!("keys.option-typed-unknown-terminal", typed),
        }
    }
}
