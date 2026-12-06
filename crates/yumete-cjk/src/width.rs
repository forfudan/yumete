//! Display width (East-Asian width) — Feature #16.
//!
//! Thin wrappers over the [`unicode-width`](https://docs.rs/unicode-width)
//! crate, which implements Unicode Standard Annex #11. Kept behind this module
//! so the rest of yumete depends on `yumete_cjk::char_width` / `str_width`
//! rather than the dependency directly.
//!
//! **This is where the width of a character is decided** (#349) — the layout,
//! the drawing, the wrap, the gutter and the click map all ask here, and the
//! one thing this module cannot know for itself is what the terminal's font
//! does with the Ambiguous block. `yumete-tui`'s `ambiguous` module asks the
//! terminal that, once, at start-up, and calls [`set_ambiguous_wide`].

use std::sync::atomic::{AtomicBool, Ordering};

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Whether East-Asian **Ambiguous** characters are two cells wide.
///
/// Annex #11 leaves this to the environment, and the environment here is the
/// font: `—` `…` `“” ‘’` `·` `※` are one cell in a Latin font and two in a CJK
/// one. Getting it wrong is not cosmetic — every one of them on a line shifts
/// the whole line, and a Chinese paragraph has dozens, so the gutter, the
/// cursor and the wrap all walk off the text.
///
/// **Narrow until something says otherwise**, which is the same answer the
/// front end reaches when it asks the terminal and the terminal will not say
/// (`ambiguous_width = "auto"`, the default). The two must agree, or anything
/// that measures before start-up finishes, or never runs `main` at all, lays
/// the page out one way and draws it the other.
///
/// Set once at startup from `[editor] ambiguous_width`: a process-wide setting,
/// because width is asked for in a hundred places that have no business knowing
/// about configuration.
static AMBIGUOUS_IS_WIDE: AtomicBool = AtomicBool::new(false);

/// Set whether Ambiguous characters count as two cells. Call once, at startup,
/// before anything is measured or drawn.
pub fn set_ambiguous_wide(wide: bool) {
    AMBIGUOUS_IS_WIDE.store(wide, Ordering::Relaxed);
}

/// Whether Ambiguous characters currently count as two cells.
pub fn ambiguous_is_wide() -> bool {
    AMBIGUOUS_IS_WIDE.load(Ordering::Relaxed)
}

/// The number of terminal cells `c` occupies **on its own**: `0` for
/// combining/zero-width characters and control characters, `2` for wide (most
/// CJK) and fullwidth characters, `1` otherwise. East-Asian Ambiguous
/// characters follow [`ambiguous_is_wide`].
///
/// Warning: **Never in a loop over a run of text** (#422). 「How wide is
/// this character」 and 「how wide is this piece of writing」 are different
/// questions, and adding the first one up does not answer the second: `Warning: ` is
/// `U+26A0` plus VS16 — one cell and nothing, added up **1**, while the
/// terminal draws an emoji **2** cells wide. Summing per `char` put every
/// column after it on that row one cell out, and cut search results between the
/// two halves of the cluster, leaving a stray variation selector on the page.
///
/// Three questions, three calls:
///
/// | asking | call |
/// | --- | --- |
/// | how wide is this run | [`str_width`] |
/// | walk it and draw it | [`crate::graphemes`] ＋ [`grapheme_width`] |
/// | how wide is each `char` of it (per-`char` styles, per-`char` columns) | [`crate::cells_per_char`] |
///
/// What is left for this one is what it says: **one** character's own width —
/// a box-drawing glyph the terminal was asked about, a constant, an assertion.
pub fn char_width(c: char) -> usize {
    if is_private_use(c) {
        return 2;
    }
    if ambiguous_is_wide() {
        UnicodeWidthChar::width_cjk(c).unwrap_or(0)
    } else {
        UnicodeWidthChar::width(c).unwrap_or(0)
    }
}

/// **Whether a renderer laying this out by plain Annex #11 will reserve one
/// cell where this editor counted two**.
///
/// [`char_width`] is the editor's answer and every measurement here agrees with
/// it — the wrap, the caret's column, the click map. `ratatui` lays its spans
/// out with plain Annex #11 instead, so for a character it reads as Ambiguous
/// it reserves a single cell and puts the next character in the one this side
/// had already spent. The glyph the *terminal* then draws is two cells wide and
/// paints over its neighbour.
///
/// Two blocks answer yes. The private-use area always does (see
/// [`is_private_use`]). The rest of the Ambiguous block does whenever
/// [`ambiguous_is_wide`] is in force; unpadded, with `ambiguous_width =
/// "wide"`, walking `l` along `a—b—c—d` puts the caret's block one cell right
/// of the character the status line names, drifting a further cell per `—` on
/// the row. The front end pads both.
///
/// Warning: **the answer moves with the setting**, because the layout's does. Asking
/// it per character rather than per block is what keeps the two in step.
pub fn needs_a_second_cell(c: char) -> bool {
    char_width(c) == 2 && UnicodeWidthChar::width(c) != Some(2)
}

/// Unicode's own way of showing a combining mark on its own: a dotted circle
/// stands in for the base it lost.
pub const DOTTED_CIRCLE: char = '\u{25cc}';

/// The picture of a line feed, for the one place a line break is **not** what
/// ends the row: inside a table cell.
///
/// From the same Control Pictures block [`control_picture`] draws from, so it
/// is one cell by the same reckoning — and not `↵`, which is East Asian
/// Ambiguous and would be one cell or two depending on a setting.
pub const LINE_FEED_PICTURE: char = '\u{240a}';

/// Whether `c` is a mark that **extends** the cluster before it rather than
/// opening one of its own — and that a renderer therefore draws in no cell.
///
/// Asked of the segmenter rather than of a category table, so it costs this
/// crate no dependency it does not already have: put an `a` in front of `c`
/// and see whether the two come back as one cluster. ZWSP (U+200B) comes back
/// as **two**, and so is not one of these: a zero-width space is a typesetting
/// decision somebody made on purpose, not a mark that lost its base.
///
/// The width test comes first and almost always answers: a character the
/// renderer gives a cell to is not one of these, whatever the segmenter would
/// say, and the string the segmenter needs is never built for it.
pub fn is_combining_mark(c: char) -> bool {
    UnicodeWidthChar::width(c) == Some(0) && crate::grapheme_count(&format!("a{c}")) == 1
}

/// The picture to draw a combining mark that has nothing to combine with.
///
/// [`grapheme_width`] charges such a cluster one cell — `.max(1)`, so a kana
/// 濁點 split off its base is not drawn as nothing, `が` coming out as `か`,
/// one codepoint of the manuscript simply gone from the page. The renderer
/// disagrees: `ratatui` lays out by plain Annex #11, gives the mark zero, and
/// leaves the charged cell blank — so without a picture the row comes out a
/// cell short, everything after it sits a cell left, and the caret's block
/// lands on the character beside the one the status line names.
///
/// Same question as [`control_picture`], same answer: what is invisible gets
/// treated as absent, so the codepoint stays in the buffer and gets a face.
/// The accent itself is not drawn — one cell is one `char` all the way through
/// the row, and the status line names the codepoint (`U+0301`).
///
/// Only a mark that **opens** its cluster is orphaned; the caller knows which
/// those are, which is why this takes a `char` and not a cluster.
pub fn orphan_mark_picture(c: char) -> Option<char> {
    is_combining_mark(c).then_some(DOTTED_CIRCLE)
}

/// Whether `c` is in a Private Use Area.
///
/// **These are two cells here, whatever Annex #11 says**. The
/// standard calls the whole PUA Ambiguous, which means 「ask the environment」,
/// and the environment this editor is written for has one answer: every
/// private-use code point it ever sees comes from Yuniversus, the font that
/// carries 宇浩's 字根, and **every glyph in that font is 1000 units — full
/// width, by construction**.
///
/// Counted as one cell, a 字根 in a 縱 hangs against the right half of its slot
/// (a half-width character's place) and its ink paints over the 縱 beside it.
///
/// Warning: **The font's advance is not what decides this.** A terminal is a grid and
/// the cells a character gets come from its width property, not from the font;
/// what the font being full-width buys is that 2 is the *right* answer here,
/// not that the terminal already knew it. See `yumete-tui`'s `ambiguous`
/// module for the half that has to ask the terminal.
pub fn is_private_use(c: char) -> bool {
    matches!(c as u32, 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD)
}

/// The width of `s` **as it will be stored**, which the terminal has no say in
/// (#327).
///
/// East-Asian Ambiguous — `→ ± ※ ① — “ ”` — is one cell in some terminals and
/// two in others, and [`ambiguous_is_wide`] follows whichever this one said.
/// That is right for drawing and wrong for writing: a table lined up with
/// those characters in it would come out **582 bytes on one terminal and 578
/// on another**, so two people editing one file, or one person moving between
/// ssh and home, would make git churn a whole table between them for nothing. And
/// it is not a 中文 problem — those characters are all over English prose.
///
/// So the file gets the narrow answer, always. The screen squares itself up at
/// the other end, when the table is drawn, by padding what it hid.
pub fn stored_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// The number of terminal cells the string `s` occupies, summed over its
/// characters (control characters contribute `0`).
pub fn str_width(s: &str) -> usize {
    // Warning: **Walk it when there is a private-use character in it.** Those count
    // two here and Annex #11 counts them one (see [`is_private_use`]), so the
    // crate's own answer is short by one for each. The scan is a `memchr`-shaped
    // pass over bytes and almost every string has none, so the walk is paid only
    // by the strings that need it.
    // Warning: **Only where the crate counted them narrow.** Under `width_cjk` the
    // whole Ambiguous block — the PUA with it — is already two, so correcting
    // there would make each one three.
    if ambiguous_is_wide() {
        return UnicodeWidthStr::width_cjk(s);
    }
    UnicodeWidthStr::width(s) + s.chars().filter(|&c| is_private_use(c)).count()
}

/// The width **a renderer that never heard of the setting** gives `s`.
///
/// Plain Annex #11, Ambiguous counted narrow, whatever [`set_ambiguous_wide`]
/// was told. ratatui lays its cells out with exactly this, so anything reading
/// a drawn buffer back — `frame_to_text`, a click map over a rendered panel —
/// has to step by *this* width and not by the editor's, or it walks off the
/// row: one `—` set wide by the editor is one cell to the renderer, and the
/// reader skips the character standing in the next one.
pub fn drawn_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Whether `s` is **East Asian Ambiguous**: one cell to [`drawn_width`], two
/// to a renderer that counts Ambiguous wide. A CJK font draws these wide
/// (`…` `·` `“`), so a picture that puts one in one cell gives it a font
/// that draws it narrow, as a terminal with a Latin font first does.
pub fn is_ambiguous(s: &str) -> bool {
    UnicodeWidthStr::width(s) != UnicodeWidthStr::width_cjk(s)
}

/// The visual width of a single grapheme cluster, using *editor* semantics.
///
/// This differs from [`str_width`] in two ways, matching Helix's `grapheme_width`:
///
/// - ASCII bytes (including control characters) count as one cell, so stray
///   control characters stay visible and editable rather than collapsing to zero
///   width.
/// - Non-ASCII clusters use the Unicode width but never less than one cell, so
///   even ill-formed clusters occupy space and can be selected and deleted.
///
/// Tabs and line breaks are contextual and handled separately — a tab's width
/// depends on the cursor's column (see [`tab_width_at`]).
///
/// **An emoji is one cluster two cells wide however it is built** (#1120),
/// as Ghostty, kitty, WezTerm and iTerm2 draw it: a ZWJ sequence (🤦🏼‍♂️,
/// 👨‍👩‍👧), a flag's pair of regional indicators (🇨🇳), a skin tone (👍🏽), a
/// VS16 (❤️, and the keycap #️⃣, whose base is ASCII). `unicode-width` 0.2
/// reads every one of these whole, and so does ratatui, which lays the row out
/// with the same crate.
///
/// Note: **ﾊﾟ and ｶﾞ are one cell**, and terminals do not agree. Unicode gives
/// the half-width voiced marks U+FF9E and U+FF9F the `Grapheme_Extend`
/// property, so the cluster keeps the mark with its kana and the mark counts
/// zero; a terminal that measures by cluster, such as Ghostty by default, draws
/// the pair in one cell. One that measures each code point with `wcwidth`,
/// which counts the mark as a half-width character of its own, draws two, and
/// the rest of that row sits one cell right of where the editor put it. The
/// cluster's reading is kept: it is the standard's, and it is the one ratatui
/// lays out, so the page and the renderer agree.
pub fn grapheme_width(g: &str) -> usize {
    match g.as_bytes().first() {
        None => 0,
        // ASCII fast path: examining the first byte is enough, and a cluster that
        // starts with ASCII is single-width regardless of any combining marks —
        // except a VS16, which asks for the emoji: `#️⃣` is two cells.
        Some(&b) if b <= 127 && !g.contains('\u{fe0f}') => 1,
        _ => str_width(g).max(1),
    }
}

/// The picture to draw `c` with when `c` is a control character (#398).
///
/// A NUL handed to a terminal is a NUL: the cell it was charged for comes out
/// blank, so a file with one in it looks like a file with nothing there — and
/// what is invisible gets treated as absent, by a reader and by the person
/// they ask about it. Unicode's Control Pictures block is exactly this: `␀`
/// `␁` … `␡`, one cell each, which is the cell [`grapheme_width`] already
/// charges an ASCII control for. So the byte stays in the buffer and gets a
/// face on the page.
///
/// `\t` and `\n` are **not** among them: a tab is a run of cells the layout
/// already knows how to spend, and a line break is not drawn at all — it is
/// the thing that ends the row.
pub fn control_picture(c: char) -> Option<char> {
    match c {
        '\t' | '\n' => None,
        '\u{7f}' => Some('\u{2421}'),
        _ if (c as u32) < 0x20 => char::from_u32(0x2400 + c as u32),
        _ => None,
    }
}

/// The number of cells a tab occupies when the cursor sits at visual column
/// `visual_x`, given a `tab_width` (the tab stop). The result advances the
/// cursor to the next multiple of `tab_width`.
pub fn tab_width_at(visual_x: usize, tab_width: usize) -> usize {
    tab_width - (visual_x % tab_width)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **私用區算兩格**。
    #[test]
    fn a_private_use_character_is_two_cells() {
        for cp in [0xE000u32, 0xE4E0, 0xF8FF, 0xF_0000, 0x10_FFFD] {
            let c = char::from_u32(cp).unwrap();
            assert!(is_private_use(c), "U+{cp:04X}");
            assert_eq!(char_width(c), 2, "U+{cp:04X}");
            assert_eq!(str_width(&format!("A{c}B")), 4, "U+{cp:04X}");
        }
        // 兩頭都不是：U+DFFF 之前、U+F900 之後。
        assert!(!is_private_use('\u{D7FF}'));
        assert!(!is_private_use('\u{F900}'));
        // **存檔的寬度不跟着動**：那一份要在每台機器上一樣（見 `stored_width`）。
        assert_eq!(stored_width("A\u{e000}B"), 3);
        // ratatui 的那一份也不動——它排格子用的就是這一支。
        assert_eq!(drawn_width("A\u{e000}B"), 3);
    }

    /// The characters Annex #11 calls Ambiguous: one cell in a Latin font, two
    /// in a CJK one. A Chinese paragraph is full of them.
    #[test]
    fn ambiguous_characters_follow_the_setting() {
        // Narrow until something sets it — the same answer the front end
        // reaches when it asks the terminal and gets no reply.
        for c in ['—', '…', '“', '”', '‘', '’', '·', '※', '←', '№'] {
            assert_eq!(char_width(c), 1, "{c} is narrow until told otherwise");
        }
        set_ambiguous_wide(true);
        for c in ['—', '…', '“', '”', '‘', '’', '·', '※', '←', '№'] {
            assert_eq!(char_width(c), 2, "{c} is wide when the font is");
        }
        assert_eq!(str_width("他說“好”——走了……"), 22);

        set_ambiguous_wide(false);
        assert_eq!(char_width('—'), 1);
        assert_eq!(char_width('“'), 1);
        // 漢字 are Wide, not Ambiguous, and never move.
        assert_eq!(char_width('中'), 2);
    }

    #[test]
    fn ascii_is_one_cell() {
        assert_eq!(char_width('a'), 1);
        assert_eq!(char_width('Z'), 1);
        assert_eq!(str_width("hello"), 5);
    }

    #[test]
    fn han_and_fullwidth_are_two_cells() {
        assert_eq!(char_width('中'), 2);
        assert_eq!(char_width('あ'), 2); // hiragana
        assert_eq!(char_width('Ａ'), 2); // fullwidth Latin A
        assert_eq!(str_width("你好"), 4);
        assert_eq!(str_width("中a"), 3);
    }

    #[test]
    fn combining_marks_are_zero_width() {
        // U+0301 COMBINING ACUTE ACCENT.
        assert_eq!(char_width('\u{0301}'), 0);
        // "e" + combining acute = one visible cell.
        assert_eq!(str_width("e\u{0301}"), 1);
    }

    #[test]
    fn control_characters_are_zero_width() {
        assert_eq!(char_width('\n'), 0);
        assert_eq!(char_width('\r'), 0);
    }

    /// **A mark with no base is charged a cell and drawn in none of it.**
    ///
    /// Otherwise the editor says 「列 1 · U+0301」 and the renderer puts the
    /// next character in that very cell, so the row comes out short and the
    /// caret lands beside the character the status line names.
    #[test]
    fn a_mark_with_no_base_gets_a_dotted_circle() {
        for c in ['\u{0301}', '\u{3099}'] {
            assert!(is_combining_mark(c), "{c:?}");
            assert_eq!(orphan_mark_picture(c), Some(DOTTED_CIRCLE), "{c:?}");
            // The cell the editor charges it, and the nothing the renderer draws.
            assert_eq!(grapheme_width(&c.to_string()), 1);
            assert_eq!(drawn_width(&c.to_string()), 0);
        }
        // A zero-width space is a typesetting decision, not a lost mark: `a`
        // and it come back as two clusters.
        for c in ['\u{200b}', 'a', '中', '\u{3000}'] {
            assert!(!is_combining_mark(c), "{c:?}");
            assert_eq!(orphan_mark_picture(c), None, "{c:?}");
        }
    }

    /// The pass over a row: only a mark that **opens** its cluster is orphaned.
    #[test]
    fn a_mark_that_has_a_base_keeps_it() {
        let mut row: Vec<char> = "e\u{0301}f".chars().collect();
        crate::show_orphan_marks(&mut row);
        assert_eq!(row.iter().collect::<String>(), "e\u{0301}f");

        let mut row: Vec<char> = "\u{0301}abc".chars().collect();
        crate::show_orphan_marks(&mut row);
        assert_eq!(
            row.iter().collect::<String>(),
            "\u{25cc}abc",
            "one char for one char"
        );
    }

    #[test]
    fn grapheme_width_uses_editor_semantics() {
        // ASCII (including control) is one cell so it stays editable.
        assert_eq!(grapheme_width("a"), 1);
        assert_eq!(grapheme_width("\t"), 1);
        // Han is two cells.
        assert_eq!(grapheme_width("中"), 2);
        // A combining sequence starting with ASCII stays one cell.
        assert_eq!(grapheme_width("e\u{0301}"), 1);
        // Wide emoji is two cells.
        assert_eq!(grapheme_width("😀"), 2);
        // The empty string is zero.
        assert_eq!(grapheme_width(""), 0);
    }

    /// #1120. Each of these is one cluster, and its width is the one the
    /// whole run gets too, so a row measured either way lines up.
    #[test]
    fn an_emoji_sequence_is_one_cluster_two_cells_wide() {
        for (g, cells) in [
            ("🤦🏼\u{200d}♂\u{fe0f}", 2),    // ZWJ, a skin tone and a VS16
            ("👨\u{200d}👩\u{200d}👧", 2), // a family joined by ZWJs
            ("🇨🇳", 2),                     // a flag's two regional indicators
            ("❤\u{fe0f}", 2),              // VS16 on a one-cell heart
            ("👍🏽", 2),                     // a skin tone
            ("#\u{fe0f}\u{20e3}", 2),      // a keycap, on an ASCII base
            ("ﾊﾟ", 1),                      // half-width kana and its voiced mark
            ("ｶﾞ", 1),
        ] {
            assert_eq!(crate::grapheme_count(g), 1, "{g} is one cluster");
            assert_eq!(grapheme_width(g), cells, "{g}");
            assert_eq!(str_width(g), cells, "{g} as a run");
            let chars: Vec<char> = g.chars().collect();
            assert_eq!(
                crate::cells_per_char(&chars).iter().sum::<usize>(),
                cells,
                "{g} per char"
            );
        }
        // A heart without its VS16 is the text one, one cell.
        assert_eq!(grapheme_width("❤"), 1);
        // A lone regional indicator is one cell, as Annex #11 says.
        assert_eq!(grapheme_width("🇨"), 1);
    }

    #[test]
    fn tab_width_advances_to_next_stop() {
        assert_eq!(tab_width_at(0, 4), 4);
        assert_eq!(tab_width_at(1, 4), 3);
        assert_eq!(tab_width_at(3, 4), 1);
        assert_eq!(tab_width_at(4, 4), 4);
    }
}
