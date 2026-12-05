//! **The colours a rendered page is drawn in**: a small palette, so the
//! preview can follow the editor's theme (`yumete_tui::preview_theme` fills
//! one from the editor's own palette, light or dark). The two defaults here
//! are GitHub's Markdown colours, which VS Code's preview also draws in.

use yumete_core::code::Token;

use crate::parse::Callout;

/// An sRGB colour with alpha, not premultiplied.
pub type Rgba = [u8; 4];

/// The palette.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Theme {
    /// The page.
    pub background: Rgba,
    /// The writing.
    pub text: Rgba,
    /// Set back: footnotes, front matter, a level-six heading's fallback.
    pub muted: Rgba,
    /// `#` to `######`.
    pub headings: [Rgba; 6],
    /// Bold and italic in a colour of their own, if the theme gives one.
    pub strong: Option<Rgba>,
    pub emphasis: Option<Rgba>,
    /// Links and wiki links.
    pub link: Rgba,
    /// A footnote's number.
    pub footnote: Rgba,
    /// `inline code`'s ink and ground.
    pub code_text: Rgba,
    pub code_inline: Rgba,
    /// A fenced code block's ground.
    pub code_block: Rgba,
    /// A quotation's words and its bar.
    pub quote: Rgba,
    pub quote_bar: Rgba,
    /// A table's lines, a rule, a heading's underline.
    pub border: Rgba,
    /// Every other table row's ground, and the heading row's ink.
    pub stripe: Rgba,
    pub table_head: Rgba,
    /// `==highlight==`'s ground.
    pub highlight: Rgba,
    /// The bar beside the paragraph the cursor is in.
    pub caret: Rgba,
    /// A list's bullets and numbers.
    pub list_marker: Rgba,
    /// Note, tip, important, warning, caution: their colour, and their
    /// ground in a `:::` container.
    pub callouts: [Rgba; 5],
    pub callout_grounds: [Rgba; 5],
    /// A formula that could not be drawn.
    pub error: Rgba,
    /// Code's colours, one for each of [`TOKENS`].
    pub syntax: [Rgba; TOKENS.len()],
}

/// Every token kind, in the order [`Theme::syntax`] holds their colours.
pub const TOKENS: [Token; 17] = yumete_core::as_preview::TOKENS;

impl Theme {
    /// GitHub's light colours (`github-markdown-css`), with GitHub's light
    /// code colours: [`yumete_core::as_preview::Colours::github_light`], the
    /// palette `:export html` prints callouts and code in.
    pub fn light() -> Theme {
        crate::look::theme_of(&yumete_core::as_preview::Colours::github_light())
    }

    /// GitHub's dark colours, with GitHub's dark code colours:
    /// [`yumete_core::as_preview::Colours::github_dark`].
    pub fn dark() -> Theme {
        crate::look::theme_of(&yumete_core::as_preview::Colours::github_dark())
    }

    fn callout_index(kind: Callout) -> Option<usize> {
        match kind {
            Callout::Note => Some(0),
            Callout::Tip => Some(1),
            Callout::Important => Some(2),
            Callout::Warning => Some(3),
            Callout::Caution => Some(4),
            Callout::Details => None,
        }
    }

    /// The colour of a callout.
    pub fn callout(&self, kind: Callout) -> Rgba {
        Theme::callout_index(kind).map_or(self.muted, |k| self.callouts[k])
    }

    /// The ground of a `:::` container.
    pub fn callout_ground(&self, kind: Callout) -> Rgba {
        Theme::callout_index(kind).map_or(self.code_block, |k| self.callout_grounds[k])
    }

    /// The colour of a run of code.
    pub fn token(&self, token: Token) -> Rgba {
        TOKENS
            .iter()
            .position(|t| *t == token)
            .map_or(self.text, |k| self.syntax[k])
    }

    /// Whether the ground is dark.
    pub fn is_dark(&self) -> bool {
        let [r, g, b, _] = self.background;
        (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 < 128
    }
}

pub use yumete_core::as_preview::tint;
