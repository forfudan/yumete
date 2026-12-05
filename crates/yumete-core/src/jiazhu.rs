//! **雙行夾注** (割注): a note inside a line of the text, set as two lines of
//! half-size characters.
//!
//! Written two ways:
//!
//! - `<small class="jiazhu">…</small>`, or a `<span>` of that class, which is
//!   what Pandoc writes. HTML, and read in every file, as `<ruby>` is;
//! - `[…]{.jiazhu}`, Pandoc's bracketed span, read in a Markdown file only,
//!   as the brace form of a reading is. The brackets inside balance, `\[`
//!   opens nothing, and nothing in a code span or a formula is read.
//!
//! A terminal has no half-size 漢字, so the editor keeps a note's characters
//! in the line, one square each, in the ink of an aside
//! ([`crate::markdown::Kind::Jiazhu`]). An export sets the two lines
//! (`html`, `typst`); on a web page `script` divides a note among the
//! lines of the text, as a printed book does.

use crate::markdown::{Kind, Span};

/// The class that says a `<small>` or a `<span>` is a note, and the one
/// attribute of the bracket form.
pub const CLASS: &str = "jiazhu";

/// What follows the closing bracket of the bracket form.
const ATTRIBUTE: &str = "{.jiazhu}";

/// The marks the second line of a note does not begin with.
pub const CLOSING: &str = "。，、；：！？）」』》〉〕】］｝”’";

/// **An HTML note opening at `at`**: where its opening tag ends, where its
/// closing tag starts, and where that ends. The tag is `small` or `span`,
/// whatever its case, with `jiazhu` among its classes; a tag of the same
/// name inside is counted, so the note closes at its own. `None` when it is
/// not such a tag, never closes before `to`, or holds nothing.
pub(crate) fn html_note(chars: &[char], at: usize, to: usize) -> Option<(usize, usize, usize)> {
    let to = to.min(chars.len());
    let (name, open) = opening_tag(chars, at, to)?;
    let named = |i: usize| {
        name.chars().enumerate().all(|(k, c)| {
            chars
                .get(i + k)
                .is_some_and(|d| d.to_ascii_lowercase() == c)
        }) && chars
            .get(i + name.len())
            .is_some_and(|c| c.is_whitespace() || matches!(c, '>' | '/'))
    };
    let mut deep = 1usize;
    let mut i = open;
    while i < to {
        if chars[i] == '<' && chars.get(i + 1) == Some(&'/') && named(i + 2) {
            let end = (i..to).find(|&k| chars[k] == '>')? + 1;
            deep -= 1;
            if deep == 0 {
                return (i > open).then_some((open, i, end));
            }
            i = end;
        } else if chars[i] == '<' && named(i + 1) {
            deep += 1;
            i += 1;
        } else {
            i += 1;
        }
    }
    None
}

/// The opening tag of a note at `at`: its name, and where it ends.
fn opening_tag(chars: &[char], at: usize, to: usize) -> Option<(&'static str, usize)> {
    if chars.get(at) != Some(&'<') {
        return None;
    }
    let mut i = at + 1;
    while i < to && chars[i].is_ascii_alphabetic() {
        i += 1;
    }
    let name: String = chars[at + 1..i]
        .iter()
        .map(char::to_ascii_lowercase)
        .collect();
    let name = ["small", "span"].into_iter().find(|n| *n == name)?;
    let mut noted = false;
    loop {
        let spaced = i;
        while i < to && chars[i].is_whitespace() {
            i += 1;
        }
        match chars.get(i).filter(|_| i < to)? {
            '>' => return noted.then_some((name, i + 1)),
            c if i > spaced && (c.is_ascii_alphabetic() || matches!(c, '_' | ':')) => {}
            _ => return None,
        }
        let attribute = i;
        while i < to
            && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '.' | ':' | '-'))
        {
            i += 1;
        }
        let is_class = chars[attribute..i]
            .iter()
            .map(char::to_ascii_lowercase)
            .eq("class".chars());
        if chars.get(i).filter(|_| i < to) != Some(&'=') {
            continue;
        }
        i += 1;
        let value = match chars.get(i).filter(|_| i < to)? {
            &quote @ ('"' | '\'') => {
                let shut = (i + 1..to).find(|&k| chars[k] == quote)?;
                let value = i + 1..shut;
                i = shut + 1;
                value
            }
            _ => {
                let from = i;
                while i < to && !chars[i].is_whitespace() && !"\"'=<>`".contains(chars[i]) {
                    i += 1;
                }
                from..i
            }
        };
        if is_class {
            let value: String = chars[value].iter().collect();
            noted |= value.split_whitespace().any(|class| class == CLASS);
        }
    }
}

/// **A bracket note opening at `at`**, `[…]{.jiazhu}`: where its closing
/// bracket is, and where the note ends, past the attribute. The brackets
/// inside balance; an escaped one, and one in a code span or a formula, is
/// not counted. `None` when the bracket does not close before `to`, holds
/// nothing, or is followed by anything but `{.jiazhu}`.
pub(crate) fn bracket_note(chars: &[char], at: usize, to: usize) -> Option<(usize, usize)> {
    let to = to.min(chars.len());
    if chars.get(at) != Some(&'[') {
        return None;
    }
    let mut deep = 1usize;
    let mut i = at + 1;
    let close = loop {
        match *chars.get(i).filter(|_| i < to)? {
            '\\' if chars.get(i + 1).is_some_and(char::is_ascii_punctuation) => i += 1,
            '`' => {
                if let Some((_, _, end)) =
                    crate::markdown::code_span(chars, i).filter(|&(_, _, end)| end <= to)
                {
                    i = end;
                    continue;
                }
            }
            '$' => {
                if let Some((open, close)) = crate::markdown::math(chars, i, to) {
                    i = close + open;
                    continue;
                }
            }
            '[' => deep += 1,
            ']' => {
                deep -= 1;
                if deep == 0 {
                    break i;
                }
            }
            _ => {}
        }
        i += 1;
    };
    let end = close + 1 + ATTRIBUTE.len();
    let attributed = end <= to && chars[close + 1..end].iter().copied().eq(ATTRIBUTE.chars());
    (attributed && close > at + 1).then_some((close, end))
}

/// **The HTML notes of a line that is not Markdown**, put among the `spans`
/// its own syntax read: the two tags as markers and the words between them
/// as [`Kind::Jiazhu`], one construct a note. A note that would cut across
/// one of those spans, or that stands in one read to the letter, is left as
/// the text it is, so the spans still nest.
pub(crate) fn with_html_notes(chars: &[char], mut spans: Vec<Span>) -> Vec<Span> {
    let mut construct = spans.iter().map(|s| s.construct + 1).max().unwrap_or(0);
    let mut added = false;
    let mut at = 0usize;
    while at < chars.len() {
        let Some((open, close, end)) = html_note(chars, at, chars.len()) else {
            at += 1;
            continue;
        };
        let holds = |kind: Kind| {
            matches!(
                kind,
                Kind::Strong
                    | Kind::Emphasis
                    | Kind::Strike
                    | Kind::Highlight
                    | Kind::Heading
                    | Kind::Link
            )
        };
        let fits = spans.iter().all(|s| {
            s.end <= at
                || s.start >= end
                || (s.start >= open && s.end <= close)
                || (s.start <= at && s.end >= end && holds(s.kind))
        });
        if !fits {
            at += 1;
            continue;
        }
        for (start, end, kind) in [
            (at, open, Kind::Marker),
            (open, close, Kind::Jiazhu),
            (close, end, Kind::Marker),
        ] {
            spans.push(Span {
                start,
                end,
                kind,
                construct,
                depth: 0,
            });
        }
        construct += 1;
        added = true;
        at = end;
    }
    if added {
        spans.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    }
    spans
}

/// Whether `text` may hold an HTML note: a cheap question to ask before a
/// line is taken apart.
pub(crate) fn might_be_in(text: &str) -> bool {
    text.contains(CLASS)
}

/// **A note's words as its two lines**: the first has the first half of the
/// graphemes, the odd one too, and the second does not begin with a closing
/// mark, which stays with the word it closes.
pub fn halves(text: &str) -> (String, String) {
    let graphemes: Vec<&str> = yumete_cjk::graphemes(text).collect();
    let closes = |k: usize| {
        graphemes
            .get(k)
            .and_then(|g| g.chars().next())
            .is_some_and(|c| CLOSING.contains(c))
    };
    let mut half = graphemes.len().div_ceil(2);
    while half < graphemes.len() && closes(half) {
        half += 1;
    }
    (graphemes[..half].concat(), graphemes[half..].concat())
}

/// **A note on a web page or in a book**: an inline box of the class, its
/// two lines the two spans inside. [`css`] sets the box, and on a web page
/// [`script`] divides it among the lines of the text.
pub(crate) fn html(text: &str, escape: fn(&str) -> String) -> String {
    let (first, second) = halves(text);
    match first.is_empty() {
        true => String::new(),
        false => format!(
            "<span class=\"{CLASS}\"><span>{}</span><span>{}</span></span>",
            escape(&first),
            escape(&second)
        ),
    }
}

/// **The rules that set [`html`]'s boxes**: an inline block of two lines at
/// half the size of the text with nothing between them, so the box is one
/// square deep; the first line is on top across the page and on the right
/// down it, as the block direction runs. A box takes no paragraph indent.
/// It is moved to stand in the square of the text's own characters: across
/// the page its last line's baseline would stand on the text's, down the
/// page its last line's centre on the text's. A line with nothing in it
/// still takes its half. Where nothing divides a note among the lines of the
/// text, as in a book, a note longer than a line is as wide as the line and
/// folds inside itself, its words still in order.
pub(crate) fn css(vertical: bool) -> String {
    let shift = match vertical {
        true => "-0.5em",
        false => "-0.12em",
    };
    format!(
        ".{CLASS} {{ display: inline-block; font-size: 50%; line-height: 1; max-inline-size: 100%; text-indent: 0; vertical-align: {shift}; }}\n\
         .{CLASS} > span {{ display: block; }}\n\
         .{CLASS} > span:empty::before {{ content: \"\\200B\"; }}\n"
    )
}

/// **What sets a web page's notes as a printed book does**, for the end of
/// the page: a note fills what is left of its line with two small lines and
/// goes on from the head of the next. Where a line ends is the browser's to
/// say, so the page measures each note and divides it there, and again when
/// its window is resized. Empty when `body` has no note.
pub(crate) fn script(body: &str) -> String {
    match body.contains(&format!("<span class=\"{CLASS}\">")) {
        true => format!("<script>\n{}</script>\n", include_str!("jiazhu.js")),
        false => String::new(),
    }
}

/// **A note in a Typst file**: a call of `jiazhu`, its two lines the two
/// content blocks. [`TYPST_DEFINITION`] defines the function. The semicolon
/// ends the call: without it Typst reads a `(` or a `.name` that the text
/// goes on with as part of the call.
pub(crate) fn typst(text: &str, escape: fn(&str) -> String) -> String {
    let (first, second) = halves(text);
    match first.is_empty() {
        true => String::new(),
        false => format!("{TYPST_CALL}{}][{}];", escape(&first), escape(&second)),
    }
}

/// How a call of the Typst function opens.
pub(crate) const TYPST_CALL: &str = "#jiazhu[";

/// **The Typst function [`typst`] calls**: a box in the line, which Typst
/// does not break, of two lines at half the size stacked with nothing
/// between them, each as deep as its type whether or not it holds anything,
/// so the box is one square deep and stands in the square of the text's own
/// characters.
pub(crate) const TYPST_DEFINITION: &str =
    "// yumete writes a note set in two small lines (雙行夾注) as\n\
     // `#jiazhu[first line][second line]`; define it to taste.\n\
     #let jiazhu(first, second) = box(baseline: 0.12em, {\n  \
     set text(size: 0.5em, top-edge: 0.88em, bottom-edge: -0.12em)\n  \
     stack(dir: ttb, spacing: 0pt, block(height: 1em, first), block(height: 1em, second))\n\
     })\n\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    fn note_text(text: &str) -> Option<String> {
        let chars = chars(text);
        let at = chars.iter().position(|&c| c == '<')?;
        let (open, close, _) = html_note(&chars, at, chars.len())?;
        Some(chars[open..close].iter().collect())
    }

    #[test]
    fn an_html_note_is_a_small_or_a_span_of_the_class() {
        assert_eq!(
            note_text("學而時習之<small class=\"jiazhu\">時者以時誦習之</small>不亦說乎")
                .as_deref(),
            Some("時者以時誦習之")
        );
        assert_eq!(
            note_text("<span class=\"jiazhu\">誦習</span>").as_deref(),
            Some("誦習")
        );
        assert_eq!(
            note_text("<SMALL CLASS='jiazhu'>誦習</SMALL>").as_deref(),
            Some("誦習")
        );
        assert_eq!(
            note_text("<span lang=\"zh\" class=\"note jiazhu\">誦習</span>").as_deref(),
            Some("誦習")
        );
        assert_eq!(
            note_text("<span class=jiazhu>誦習</span>").as_deref(),
            Some("誦習")
        );
        // Another class, another element, no class, never closed, empty.
        assert_eq!(note_text("<small class=\"jiazhus\">誦習</small>"), None);
        assert_eq!(note_text("<b class=\"jiazhu\">誦習</b>"), None);
        assert_eq!(note_text("<small>誦習</small>"), None);
        assert_eq!(note_text("<small class=\"jiazhu\">誦習"), None);
        assert_eq!(note_text("<small class=\"jiazhu\"></small>"), None);
        assert_eq!(note_text("<smaller class=\"jiazhu\">誦習</smaller>"), None);
    }

    #[test]
    fn a_span_inside_a_span_note_does_not_close_it() {
        assert_eq!(
            note_text("<span class=\"jiazhu\">時者<span lang=\"zh\">以時</span>誦習之</span>後")
                .as_deref(),
            Some("時者<span lang=\"zh\">以時</span>誦習之")
        );
    }

    #[test]
    fn a_bracket_note_balances_and_takes_one_attribute() {
        let found = |text: &str| {
            let chars = chars(text);
            bracket_note(&chars, 0, chars.len())
                .map(|(close, end)| (chars[1..close].iter().collect::<String>(), end))
        };
        assert_eq!(
            found("[時者以時誦習之]{.jiazhu}不亦說乎"),
            Some(("時者以時誦習之".into(), 18))
        );
        assert_eq!(
            found("[時者[以時]誦習之]{.jiazhu}"),
            Some(("時者[以時]誦習之".into(), 20))
        );
        assert_eq!(
            found("[時者\\]誦習之]{.jiazhu}"),
            Some(("時者\\]誦習之".into(), 18))
        );
        assert_eq!(
            found("[時者`]`誦習之]{.jiazhu}"),
            Some(("時者`]`誦習之".into(), 19))
        );
        assert_eq!(
            found("[時者$a]$誦習之]{.jiazhu}"),
            Some(("時者$a]$誦習之".into(), 20))
        );
        assert_eq!(found("[時者以時]{.jiazhu .x}"), None);
        assert_eq!(found("[時者以時]{#jiazhu}"), None);
        assert_eq!(found("[時者以時](x)"), None);
        assert_eq!(found("[時者以時] {.jiazhu}"), None);
        assert_eq!(found("[]{.jiazhu}"), None);
        assert_eq!(found("[時者以時{.jiazhu}"), None);
    }

    #[test]
    fn a_note_in_a_plain_file_is_two_markers_and_its_words() {
        let line = chars("學而時習之<small class=\"jiazhu\">時者以時誦習之</small>不亦說乎");
        let spans = with_html_notes(&line, Vec::new());
        let kinds: Vec<(usize, usize, Kind)> =
            spans.iter().map(|s| (s.start, s.end, s.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (5, 27, Kind::Marker),
                (27, 34, Kind::Jiazhu),
                (34, 42, Kind::Marker)
            ]
        );
        assert!(spans.iter().all(|s| s.construct == spans[0].construct));
        // A note cut across by a span of the file's own syntax is left alone.
        let cut = Span {
            start: 0,
            end: 30,
            kind: Kind::Strong,
            construct: 1,
            depth: 0,
        };
        assert_eq!(with_html_notes(&line, vec![cut]), vec![cut]);
        let literal = Span {
            start: 0,
            end: line.len(),
            kind: Kind::Code,
            construct: 1,
            depth: 0,
        };
        assert_eq!(with_html_notes(&line, vec![literal]), vec![literal]);
    }

    #[test]
    fn a_note_is_halved_the_odd_one_first() {
        let halved = |text: &str| {
            let (first, second) = halves(text);
            format!("{first}/{second}")
        };
        assert_eq!(halved("時者以時誦習之"), "時者以時/誦習之");
        assert_eq!(halved("誦習"), "誦/習");
        assert_eq!(halved("習"), "習/");
        assert_eq!(halved(""), "/");
        // A grapheme is one, whatever it is made of.
        assert_eq!(halved("e\u{301}a\u{308}o"), "e\u{301}a\u{308}/o");
        // A long note is still one note: nothing cuts it but the page.
        let long = "永和九年歲在癸丑暮春之初會于會稽山陰之蘭亭脩禊事也群賢畢至少長咸集此地有崇山峻嶺茂林脩竹";
        assert_eq!(halved(long), "永和九年歲在癸丑暮春之初會于會稽山陰之蘭亭脩/禊事也群賢畢至少長咸集此地有崇山峻嶺茂林脩竹");
    }

    #[test]
    fn the_second_line_does_not_begin_with_a_closing_mark() {
        assert_eq!(
            halves("時者以時。誦習之"),
            ("時者以時。".to_string(), "誦習之".to_string())
        );
        assert_eq!(
            halves("時者以」。誦習之也"),
            ("時者以」。".to_string(), "誦習之也".to_string())
        );
    }

    #[test]
    fn a_page_with_a_note_carries_the_script_that_divides_it() {
        let page = script("學而<span class=\"jiazhu\"><span>誦</span><span>習</span></span>");
        assert!(
            page.starts_with("<script>\n") && page.ends_with("</script>\n"),
            "{page}"
        );
        assert_eq!(page.matches("</script").count(), 1);
        assert_eq!(script("<p>學而時習之</p>"), "");
    }

    #[test]
    fn a_note_is_written_as_a_box_of_two_lines() {
        assert_eq!(
            html("時者以時誦習之", crate::export::escape_html),
            "<span class=\"jiazhu\"><span>時者以時</span><span>誦習之</span></span>"
        );
        assert_eq!(
            html("a<b", crate::export::escape_html),
            "<span class=\"jiazhu\"><span>a&lt;</span><span>b</span></span>"
        );
        assert_eq!(
            typst("時者以時誦習之", str::to_string),
            "#jiazhu[時者以時][誦習之];"
        );
    }
}
