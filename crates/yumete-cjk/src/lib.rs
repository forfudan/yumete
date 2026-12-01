//! `yumete-cjk` — CJK-aware text metrics for yumete.
//!
//! Two things that a CJK-first editor must get right, kept in one small,
//! dependency-light crate so the rest of yumete can rely on them:
//!
//! - **Display width** ([`width`], Feature #16): how many terminal cells a
//!   character or string occupies. Han characters, kana, and most fullwidth
//!   forms take two cells; combining marks take zero. The editor uses this for
//!   cursor columns, alignment, and soft-wrap, never assuming one character is
//!   one cell.
//! - **Grapheme clusters** ([`grapheme`], Feature #17): where the user-perceived
//!   "characters" actually begin and end. Combining sequences, ideographic
//!   variation sequences (IVS), and emoji ZWJ sequences are single graphemes, so
//!   cursor motion and deletion move over them as a unit.
//!
//! ## Reusing the ecosystem, not reinventing it
//!
//! The underlying algorithms come from mature crates — the same ones Helix uses:
//! [`unicode-width`](https://docs.rs/unicode-width) (Unicode Annex #11) for
//! width, and [`unicode-segmentation`](https://docs.rs/unicode-segmentation)
//! (Unicode Annex #29) for grapheme clusters. This crate only adds thin,
//! editor-specific helpers on top: [`grapheme_width`](width::grapheme_width) and
//! [`tab_width_at`](width::tab_width_at). Rope-aware cursor navigation over large
//! files will use `unicode-segmentation`'s incremental `GraphemeCursor` directly
//! over the rope's chunks in `yumete-core`, rather than materializing whole lines.
//!
//! ## CJK in the terminal (Feature #18)
//!
//! yumete guarantees correct *width and motion math* regardless of the host
//! terminal. Whether a given glyph actually *renders* — and which fallback font
//! is used for rare Han characters, IVS, or PUA roots — depends on the terminal
//! emulator and its font configuration, which yumete cannot control. For the
//! Yuhao schemes, configure the terminal's font (or its fallback chain) to
//! include a wide-coverage CJK font such as the bundled `Yuniversus.ttf`.

pub mod actions;
pub mod blocks;
pub mod flavor;
pub mod grapheme;
pub mod keymap;
pub mod reading;
pub mod segment;
pub mod vertical;
pub mod width;
pub mod word;

/// **Whether the editor speaks English**, set once by the front
/// end from the language it settled on. Kept here, below every crate, so a
/// config complaint can be worded in the reader's language without the
/// config crate depending on the messages table.
static SPEAKS_ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Say whether messages are to be English from now on.
pub fn set_speaks_english(on: bool) {
    SPEAKS_ENGLISH.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether messages are English (false: Chinese).
pub fn speaks_english() -> bool {
    SPEAKS_ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}

/// **Which script the Chinese is in**, beside [`speaks_english`]: a reader
/// who asked for 简体 gets 简体 from the crates below the messages table too.
static SPEAKS_SIMPLIFIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Say whether Chinese messages are to be Simplified from now on.
pub fn set_speaks_simplified(on: bool) {
    SPEAKS_SIMPLIFIED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether Chinese messages are Simplified (false: Traditional).
pub fn speaks_simplified() -> bool {
    SPEAKS_SIMPLIFIED.load(std::sync::atomic::Ordering::Relaxed)
}

pub use grapheme::{
    cells_per_char, grapheme_count, graphemes, next_grapheme_boundary, nth_grapheme, show_orphan_marks,
    prev_grapheme_boundary,
};
pub use flavor::{Flavor, FlavorItem, FlavorLevel, ItemInfo};
pub use keymap::{read_which_wrap, KeyGroup, KeyPreset, KeyShape, KeyShapes, Rules, WHICH_WRAP};
pub use reading::{split_charset, NoReader, Reader, CHARSET_TAGS};
pub use segment::{
    best_path, CategorySegmenter, CoarseSegmenter, DictionarySegmenter, Memo, SegmentMemo,
    Segmenter, WithWords, WordLevel, WordList, WordMark, WordSource,
};
pub use vertical::{
    hangs_in_the_margin, margin_form, narrow_form, opens_a_pair, vertical_form, vertical_quote_form,
    vertical_grapheme, Layout, VerticalKeys,
    DEFAULT_ZONG_GAP, DEFAULT_ZONG_LENGTH, Margin, TATECHUYOKO_CLASSIC, TATECHUYOKO_MAX,
};
pub use width::{
    ambiguous_is_wide, char_width, control_picture, drawn_width, grapheme_width, is_ambiguous, is_combining_mark,
    is_private_use, needs_a_second_cell, orphan_mark_picture, set_ambiguous_wide, stored_width,
    str_width, tab_width_at, DOTTED_CIRCLE, LINE_FEED_PICTURE,
};
pub use word::{
    is_han, is_segmentable, ranges_around_cjk, word_ranges, word_ranges_big, word_ranges_coarse,
};
