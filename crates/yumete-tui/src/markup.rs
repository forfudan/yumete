use super::*;

/// [`markup_style`], with the rest of the line to hand: under a borrowed theme
/// a mark takes the colour of **what it marks**.
///
/// One Dark Pro colours `**` as bold, a backtick yellow, a link's brackets red
/// and its address purple; this editor's own themes set every mark back in one
/// grey, which is what [`markup_style`] answers alone. `ch` is the character
/// being drawn: a link's closing mark is `](address)` in one run, and only its
/// brackets are brackets.
pub(crate) fn markup_style_in(
    span: &yumete_core::markdown::Span,
    all: &[yumete_core::markdown::Span],
    ch: Option<char>,
    ink: crate::theme::Palette,
) -> Style {
    use yumete_core::markdown::Kind;
    // A heading's level is how many `#`s open it — Tokyo Night gives each
    // level its own colour. A line has one heading mark at most.
    if matches!(span.kind, Kind::Heading | Kind::HeadingMark) && ink.borrowed() {
        let level = all
            .iter()
            .find(|s| s.kind == Kind::HeadingMark)
            .map_or(1, |mark| mark.end - mark.start)
            .clamp(1, 6);
        let colour = ink
            .pinned(|p| p.headings[level - 1])
            .unwrap_or_else(|| ink.text());
        return match span.kind {
            Kind::Heading => Style::default().fg(colour).add_modifier(Modifier::BOLD),
            // Gruvbox's `#`s are punctuation grey whatever the level.
            _ => {
                let mark = ink.pinned(|p| p.heading_mark.unwrap_or(p.headings[level - 1]));
                Style::default().fg(mark.unwrap_or(colour))
            }
        };
    }
    // 墨香 gives each heading level a hue; the `#`s stay grey,
    // since their count already says the level.
    if span.kind == Kind::Heading {
        let level = all
            .iter()
            .find(|s| s.kind == Kind::HeadingMark)
            .map_or(1, |mark| mark.end - mark.start)
            .clamp(1, 6);
        if let Some(colour) = ink.prose(|p| p.headings[level - 1]) {
            return Style::default().fg(colour).add_modifier(Modifier::BOLD);
        }
    }
    // **Inline code's backticks are the code's**: Typst's highlighter draws a
    // raw span whole, delimiters and all, and Markdown's inline code follows
    // the same rule. A borrowed theme keeps its own colour for them
    // (`code_mark`, below).
    if span.kind == Kind::Marker
        && !ink.borrowed()
        && all
            .iter()
            .any(|s| s.construct == span.construct && s.kind == Kind::Code)
    {
        return markup_style(Kind::Code, ink);
    }
    if span.kind != Kind::Marker || !ink.borrowed() {
        return markup_style(span.kind, ink);
    }
    let owner = all
        .iter()
        .find(|s| s.construct == span.construct && s.kind != Kind::Marker);
    let pin = |pick: fn(&yumete_config::Pinned) -> (u8, u8, u8)| {
        Style::default().fg(ink.pinned(pick).unwrap_or_else(|| ink.marker()))
    };
    match owner.map(|o| o.kind) {
        Some(Kind::Strong) => pin(|p| p.bold_mark).add_modifier(Modifier::BOLD),
        Some(Kind::Emphasis) => pin(|p| p.italic_mark).add_modifier(Modifier::ITALIC),
        Some(Kind::Code) => pin(|p| p.code_mark),
        Some(Kind::Strike) => pin(|p| p.deleted_mark),
        Some(Kind::Link | Kind::WikiLink) => match ch {
            Some('[' | ']' | '!') => pin(|p| p.link_bracket),
            Some('(' | ')') => pin(|p| p.link_paren),
            _ => pin(|p| p.link_address),
        },
        _ => markup_style(span.kind, ink),
    }
}

/// [`markup_style_in`] for the character at `at` (a char index in its line),
/// with the answer that needs the position: a character both
/// bold and italic takes the theme's colour for both, whichever run is laid
/// last. Both renderers ask this, so 橫書 and 縱書 agree.
pub(crate) fn markup_style_at(
    span: &yumete_core::markdown::Span,
    all: &[yumete_core::markdown::Span],
    at: usize,
    ch: Option<char>,
    ink: crate::theme::Palette,
) -> Style {
    use yumete_core::markdown::Kind;
    let style = markup_style_in(span, all, ch, ink);
    let other = match span.kind {
        Kind::Strong => Kind::Emphasis,
        Kind::Emphasis => Kind::Strong,
        _ => return style,
    };
    match ink.prose(|p| p.bold_italic) {
        Some(both)
            if all
                .iter()
                .any(|r| r.kind == other && r.start <= at && at < r.end) =>
        {
            style.fg(both)
        }
        _ => style,
    }
}

/// **The runs a line is coloured by, from its syntax tree**: a
/// Typst manuscript's, where the editor holds a tree for it, or `None`, and
/// the markup runs colour the line. A theme that sets no prose colours
/// leaves Typst to the markup runs: `None` there too.
pub(crate) fn tree_colours(
    editor: &Editor,
    line: usize,
    ink: crate::theme::Palette,
) -> Option<Vec<yumete_core::markdown::Span>> {
    ink.prose(|p| p.bold)?;
    editor.typst_colours(line)
}

/// **The tags in a line's comments, in the diagnostics' colours**:
/// `TODO:`, `FIXME(ann):`, a bare `NOTE`, as helix marks them
/// ([`yumete_core::code::comment_tags`]), as `(start, end, style)` in the
/// line's chars. Comments only, code's and prose's alike (`//`, `<!-- -->`,
/// `%%…%%`): a 「Note:」 in a sentence is a word. Both renderers ask this.
pub(crate) fn comment_tag_styles(
    line: impl FnOnce() -> Vec<char>,
    runs: &[yumete_core::markdown::Span],
    ink: crate::theme::Palette,
) -> Vec<(usize, usize, Style)> {
    use yumete_core::code::{TagLevel, Token};
    use yumete_core::markdown::Kind;
    let comment = |kind: Kind| matches!(kind, Kind::Comment | Kind::Token(Token::Comment));
    if !runs.iter().any(|r| comment(r.kind)) {
        return Vec::new();
    }
    let line = line();
    let mut out = Vec::new();
    for run in runs.iter().filter(|r| comment(r.kind)) {
        let (a, b) = (run.start.min(line.len()), run.end.min(line.len()));
        for tag in yumete_core::code::comment_tags(&line[a..b]) {
            let colour = match tag.level {
                TagLevel::Error => ink.mark(),
                TagLevel::Warning => ink.amber(),
                TagLevel::Info => ink.azure(),
                TagLevel::Hint => ink.furniture(),
            };
            out.push((
                a + tag.name.start,
                a + tag.name.end,
                Style::default().fg(colour).add_modifier(Modifier::BOLD),
            ));
            if let Some(user) = tag.user {
                out.push((
                    a + user.start,
                    a + user.end,
                    markup_style(Kind::Token(Token::Constant), ink),
                ));
            }
        }
    }
    out
}

/// **The colours the input wrote**, over a cell drawn in `under`
/// (`ye --pager`, [`yumete_core::ink`]), with `page` the page's own ink and
/// paper. The sixteen basic colours are the terminal's own palette entries,
/// so the reader's terminal theme decides them; what the input leaves unset
/// stays the cell's, or the page's.
///
/// Reverse swaps the two here, on the cell, so the layers drawn over it
/// later (a search hit, the selection, the caret) are not turned inside out
/// with it. A side neither the cell nor the page names is the terminal's own
/// (`[theme] ground = "terminal"`), which only the terminal knows: there the
/// terminal is asked to reverse the cell itself.
pub(crate) fn input_ink_style(ink: &yumete_core::ink::Ink, under: Style, page: Style) -> Style {
    use yumete_core::ink::Shade;
    let colour = |shade: Shade| match shade {
        Shade::Rgb(r, g, b) => Color::Rgb(r, g, b),
        Shade::Palette(n) => match n {
            0 => Color::Black,
            1 => Color::Red,
            2 => Color::Green,
            3 => Color::Yellow,
            4 => Color::Blue,
            5 => Color::Magenta,
            6 => Color::Cyan,
            7 => Color::Gray,
            8 => Color::DarkGray,
            9 => Color::LightRed,
            10 => Color::LightGreen,
            11 => Color::LightYellow,
            12 => Color::LightBlue,
            13 => Color::LightMagenta,
            14 => Color::LightCyan,
            15 => Color::White,
            n => Color::Indexed(n),
        },
    };
    let named = |c: Option<Color>| c.filter(|c| *c != Color::Reset);
    let mut fg = ink.fg.map(colour).or(named(under.fg)).or(named(page.fg));
    let mut bg = ink.bg.map(colour).or(named(under.bg)).or(named(page.bg));
    let mut style = under;
    match (ink.reverse, fg.is_some() && bg.is_some()) {
        (true, true) => std::mem::swap(&mut fg, &mut bg),
        (true, false) => style = style.add_modifier(Modifier::REVERSED),
        (false, _) => {}
    }
    style.fg = fg.or(under.fg);
    style.bg = bg.or(under.bg);
    for (on, bit) in [
        (ink.bold, Modifier::BOLD),
        (ink.dim, Modifier::DIM),
        (ink.italic, Modifier::ITALIC),
        (ink.underline, Modifier::UNDERLINED),
    ] {
        if on {
            style = style.add_modifier(bit);
        }
    }
    style
}

/// **Where a list item's marker is** in its line — `-`, `*`, `+`, `3.` or `3)` —
/// as a char range, for a borrowed theme to colour it.
pub(crate) fn list_mark(line: &str) -> Option<std::ops::Range<usize>> {
    let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
    let rest: Vec<char> = line.chars().skip(indent).collect();
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    let len = match (rest.first(), digits) {
        (Some('-' | '*' | '+'), 0) => 1,
        (_, 1..=9) if matches!(rest.get(digits), Some('.' | ')')) => digits + 1,
        _ => return None,
    };
    matches!(rest.get(len), Some(' ' | '\t') | None).then_some(indent..indent + len)
}

/// How a Markdown run is set.
///
/// The markup itself is *shown* and set back; what it marks is set forward.
/// Nothing is hidden, because the file is the manuscript — the page says what
/// is in it, and says which part of that is scaffolding.
pub(crate) fn markup_style(kind: yumete_core::markdown::Kind, ink: crate::theme::Palette) -> Style {
    use yumete_core::markdown::Kind;
    // **A borrowed theme's Markdown is its own**: One Dark Pro's
    // `markup.*` colours, value for value. The weight stays this editor's — a
    // terminal cannot make a heading bigger, so it is still bold.
    if ink.borrowed() {
        let pin = |pick: fn(&yumete_config::Pinned) -> (u8, u8, u8)| {
            Style::default().fg(ink.pinned(pick).unwrap_or_else(|| ink.text()))
        };
        match kind {
            Kind::Heading => return pin(|p| p.headings[0]).add_modifier(Modifier::BOLD),
            Kind::HeadingMark => return pin(|p| p.heading_mark.unwrap_or(p.headings[0])),
            Kind::Strong => return pin(|p| p.bold).add_modifier(Modifier::BOLD),
            Kind::Emphasis => return pin(|p| p.italic).add_modifier(Modifier::ITALIC),
            Kind::Code => return pin(|p| p.code),
            Kind::Link | Kind::WikiLink => {
                let style = pin(|p| p.link_text).add_modifier(Modifier::UNDERLINED);
                return match ink.pinned_says(|p| p.link_italic) {
                    true => style.add_modifier(Modifier::ITALIC),
                    false => style,
                };
            }
            Kind::Strike => return pin(|p| p.deleted).add_modifier(Modifier::CROSSED_OUT),
            _ => {}
        }
    }
    // **Weight for prose, 品色 for what is not prose** (#449).
    //
    // Bold, italic and a heading *are* writing, marked by weight — and in 墨香
    // by hues as well ([`yumete_config::Prose`]), since weight alone makes a
    // page duller than Catppuccin. But 行内代碼, a quotation and a link are
    // **not writing**, and marking them by being one rung dimmer says 「less
    // important」 about the most exact thing on the line. It is also the first
    // mark to go as the page darkens: dimming the ink from 13.7:1 to 10:1
    // takes 行内代碼 from 7.3:1 to 5.5:1 against the paper, because every rung
    // is a fraction of the ink.
    //
    // So the three of them take 官服品色 — an ordered system, spent in order:
    // 紫 for a literal, 綠 for someone else's words, 藍 for an address. All of
    // them sit **below the prose** in contrast, so the writing is still the
    // brightest thing on the page.
    //
    // A **ground** is not part of this: the backtick is drawn, so the run's
    // extent is already visible. `:theme-fill` (on) adds one for whoever wants
    // the box.
    let filled = |style: Style, rung| match ink.fill() {
        true => style.bg(ink.at(rung)),
        false => style,
    };
    match kind {
        // A real rung, not `DIM`: a terminal that ignores DIM would draw
        // `**` exactly like the word between them, which is the whole of
        // 所見即所得 gone.
        Kind::Marker | Kind::HeadingMark | Kind::Html => Style::default().fg(ink.marker()),
        // A 夾注 is part of the book and read beside it: the ink of an
        // aside, upright, where a 批注 is set further back and slanted.
        Kind::Jiazhu => Style::default().fg(ink.quiet()),
        // A terminal cannot make a heading bigger, and bold is what it has.
        // A colour five ΔE from the ink gives a third of a stop of contrast
        // — the weight does all the work.
        // 金, because a heading is not prose and the page is otherwise grey.
        // Weight alone says it in a hundred-line file and stops saying it in
        // a chapter: bold prose and a heading are the same colour, and the eye
        // has to read them to tell them apart. (A theme with `Prose` colours
        // each level instead, in `markup_style_in`, which knows the level.)
        Kind::Heading => Style::default().fg(ink.gold()).add_modifier(Modifier::BOLD),
        // Bold and italic: weight or slant, and the theme's rose if it has one.
        Kind::Strong => match ink.prose(|p| p.bold) {
            Some(c) => Style::default().fg(c).add_modifier(Modifier::BOLD),
            None => Style::default().add_modifier(Modifier::BOLD),
        },
        Kind::Emphasis => match ink.prose(|p| p.italic) {
            Some(c) => Style::default().fg(c).add_modifier(Modifier::ITALIC),
            None => Style::default().add_modifier(Modifier::ITALIC),
        },
        // 一至三品: a literal, to be read character for character.
        Kind::Code => filled(Style::default().fg(ink.purple()), yumete_config::rung::BAND),
        // **公式和代碼是同一種東西**：一個要逐字讀的字面。同一個紫，**但沒有那塊
        // 底色**——一段公式常常佔半行，給它一塊底等於在正文裏開一個方塊；而代碼
        // 是行內的一小截，那塊底正是它的邊界。
        Kind::Math => Style::default().fg(ink.purple()),
        // 一個交叉引用就是一條鏈接，指向這本書裏的別處。
        Kind::Ref => Style::default()
            .fg(ink.azure())
            .add_modifier(Modifier::UNDERLINED),
        // 標籤是被指的那一頭——它不是正文，是寫稿的人留給自己的一個錨。
        Kind::Label => Style::default().fg(ink.furniture()),
        // CROSSED_OUT is not everywhere, so the rung carries it as well.
        Kind::Strike => Style::default()
            .fg(ink.furniture())
            .add_modifier(Modifier::CROSSED_OUT),
        // 八至九品: an address is the lowest rank on the page. The underline
        // stays — it is what says 「link」 on a terminal with no colour.
        Kind::Link | Kind::WikiLink => Style::default()
            .fg(ink.azure())
            .add_modifier(Modifier::UNDERLINED),
        // A highlighter pen leaves a ground, so this is a ground — and the pen
        // is 朱, washed until the ink still reads on it.
        Kind::Highlight => Style::default().bg(ink.wash()).fg(ink.text()),
        // A footnote *is* a 朱批.
        Kind::Footnote => Style::default().fg(ink.mark()),
        // **紅刪綠增** (#499), the one place on this page where a colour means
        // what it means everywhere else in the world rather than what the 品色
        // ladder says. 朱 is already 「這裏不對」 and 綠 is already 六七品, so
        // the two ranks that were free are also the two a reader of any diff
        // already knows. The ink says which and the ground says *where* — a
        // changed 的 is one character wide, and one character of coloured ink
        // in a paragraph is not findable.
        // Warning: **走 `vcs`，不走 `short_wash`。** 這幾個字坐在**整行那一層淡底上**，
        // 不是坐在白紙上——而 `panel.rs` 那一頭量過：「中間那一檔（`short_wash`，
        // 1.5）量過，離淡底太近，一眼分不出來」。浮窗用的也是這一檔。
        Kind::Gone => Style::default()
            .bg(ink.vcs(crate::theme::Accent::Mark))
            .fg(ink.text()),
        Kind::Added => Style::default()
            .bg(ink.vcs(crate::theme::Accent::Green))
            .fg(ink.text()),
        // **一整行的底，比詞那一層淡。** 兩稿並排讀，行是「哪一
        // 稿」，詞是「改了哪幾個」——同一個顏色兩個響度，而 `washed` 正是「攤
        // 在一大片上」那一檔（它的註釋寫着一片 1.5:1 的色太髒）。
        Kind::GoneRow => Style::default()
            .bg(ink.washed(crate::theme::Accent::Mark))
            .fg(ink.text()),
        Kind::AddedRow => Style::default()
            .bg(ink.washed(crate::theme::Accent::Green))
            .fg(ink.text()),
        // Not part of the book: set back, but never hidden and never below
        // reading — a note you cannot see is a note you will not act on, and
        // this one measured 2.54:1.
        Kind::Comment => Style::default()
            .fg(ink.furniture())
            .add_modifier(Modifier::ITALIC),
        // Typst's own code: the instructions that make the page, not decoration
        // around writing. Set back, never taken away.
        // Typst's own code: a literal too, and the same rank.
        Kind::Code2 => Style::default().fg(ink.purple()),
        // **Code in its own grammar's colours** (#420), after the themes
        // everyone already reads code in — One Dark, Catppuccin, VS Code's
        // Dark+ agree on nearly all of it: keywords purple, functions blue,
        // types yellow, strings green, numbers orange, comments grey and
        // italic, and **names in the plain foreground**.
        //
        // Every rank and its second tone has a job here, **except 朱**, which
        // only ever says 「這裏不對」:
        //
        // | 主調 | 變調 |
        // | --- | --- |
        // | 金 property, key, attribute | 黃 type |
        // | 朱 — | 橙 number, constant |
        // | 紫 keyword | 粉 self, this |
        // | 藍 function | 青 escape, `{…}` |
        // | 綠 string | 黃綠 HTML tag |
        Kind::Token(token) => {
            use yumete_core::code::Token;
            let fg = |c| Style::default().fg(c);
            // **A borrowed theme's code is its own, value for value**:
            // a reader who knows One Dark finds every keyword
            // where it was. Operators and punctuation are the text colour there.
            if ink.borrowed() {
                let pin = |pick: fn(&yumete_config::Pinned) -> (u8, u8, u8)| {
                    fg(ink.pinned(pick).unwrap_or_else(|| ink.text()))
                };
                let leaning = |style: Style, italic: bool| match italic {
                    true => style.add_modifier(Modifier::ITALIC),
                    false => style,
                };
                let italic = |pick: fn(&yumete_config::Pinned) -> bool| ink.pinned_says(pick);
                return match token {
                    Token::Plain => pin(|p| p.plain),
                    Token::Operator => pin(|p| p.operator),
                    Token::Punctuation => pin(|p| p.punctuation),
                    Token::Number => pin(|p| p.number),
                    Token::Parameter => {
                        leaning(pin(|p| p.parameter), italic(|p| p.parameter_italic))
                    }
                    Token::Keyword => pin(|p| p.keyword),
                    Token::Builtin => leaning(pin(|p| p.this), italic(|p| p.this_italic)),
                    Token::Function => leaning(pin(|p| p.function), italic(|p| p.function_italic)),
                    Token::BuiltinFunction => leaning(
                        pin(|p| p.builtin_function),
                        italic(|p| p.builtin_function_italic),
                    ),
                    Token::Escape => pin(|p| p.escape),
                    Token::Property => pin(|p| p.property),
                    Token::Attribute => {
                        leaning(pin(|p| p.attribute), italic(|p| p.attribute_italic))
                    }
                    Token::Type => leaning(pin(|p| p.types), italic(|p| p.types_italic)),
                    Token::String => pin(|p| p.string),
                    Token::Tag => pin(|p| p.tag),
                    Token::Constant => pin(|p| p.constant),
                    Token::Comment => leaning(pin(|p| p.comment), italic(|p| p.comment_italic)),
                };
            }
            match token {
                Token::Plain | Token::Operator | Token::Parameter => fg(ink.text()),
                Token::Keyword => fg(ink.purple()),
                Token::Builtin => fg(ink.pink()),
                Token::Function | Token::BuiltinFunction => fg(ink.azure()),
                Token::Escape => fg(ink.cyan()),
                Token::Property | Token::Attribute => fg(ink.gold()),
                Token::Type => fg(ink.amber()),
                Token::String => fg(ink.green()),
                Token::Tag => fg(ink.lime()),
                Token::Constant | Token::Number => fg(ink.orange()),
                Token::Comment => fg(ink.furniture()).add_modifier(Modifier::ITALIC),
                Token::Punctuation => fg(ink.marker()),
            }
        }
    }
}

/// **The ground a table's row `nth` sits on** — the one answer, for every way
/// a table is drawn (#458).
///
/// `0` is the header, `1` the `---` rule under it, and the body counts on from
/// `2`. There are two renderers — a `|` table read in a chapter, and the
/// whole-window grid `t t` hands the pane — and 「to tf tb tt 的隔行底色应该是
/// 统一的参数」: a reader who turns the same table over four ways must not get
/// four answers. So neither renderer holds a number; both call this.
///
/// Warning: **第 88, not the paper.** The stripe began a whole rung out, at 第 90 —
/// which *is* the page — so every other row said two things at once: 「a
/// different row」 and 「out of the table」. 「对比太强烈」.
///
/// Warning: **And a ground is not a mark: the area does the work.** 1.09:1 is
/// invisible on a tick or a rule and plenty across a row of cells — 「底色虽然
/// 靠近，但是因为面积大，还是有很好的区分效果」.
pub(crate) fn table_row_depth(nth: usize) -> Option<i32> {
    // **Two grounds, and one of them is the paper** (#480). Three grounds —
    // a louder one for the header, two quieter ones alternating under the
    // body — would be one more than a table has things to say: the rows
    // already alternate.
    //
    // So the rows simply alternate, the header included, and every other row
    // is the page itself. Warning: **The header is still told apart** — by its ink,
    // which is 金, the colour this palette gives a table's header
    // row. Ground says 「which row」, ink says 「which kind of row」, and neither
    // is asked to do the other's job.
    // Warning: **`None` is 「whatever is under it」, not 「the paper」.** Naming the
    // paper would be right on a page and wrong inside a `:::`, where what is
    // under the row is the callout's wash — the table would punch a hole in
    // it.
    match nth {
        // Warning: **The header and the rule under it are one thing** (#486), so they
        // take one ground — and the page's, because the header is already told
        // apart by its ink. Banding the header alone would split the two: a
        // band that stops at the `---` reads as a row of its own with a line
        // under it, rather than as a head.
        0 | 1 => None,
        // **How deep, not which rung** (#488). Four rungs under whatever the
        // row sits on: the paper on an ordinary page — which is 第 86 檔 to the
        // character, so nothing there moves — and the callout's own wash inside
        // a `:::`, which is what makes the band read as part of the block
        // instead of a patch stuck on it.
        n if n % 2 == 0 => Some(i32::from(
            yumete_config::rung::PAPER - yumete_config::rung::WORD_TINT,
        )),
        _ => None,
    }
}

/// A 品色 block's style: the colour on the writing, and what is under it.
///
/// Three cases, and the third is the one that was missed: **inside a `:::` the
/// callout's wash is the ground**, whatever `:theme-fill` says, because the
/// callout is a rectangle and a hole in it is not a style, it is a mistake.
fn inked(
    colour: ratatui::style::Color,
    inside: Option<yumete_core::markdown::Callout>,
    ink: crate::theme::Palette,
) -> Style {
    match (inside, ink.fill()) {
        (Some(callout), _) => Style::default().bg(ink.washed(wash_of(callout))).fg(colour),
        (None, true) => Style::default()
            .bg(ink.at(yumete_config::rung::BAND))
            .fg(colour),
        (None, false) => Style::default().fg(colour),
    }
}

/// Which colour a callout wears — GitHub's five, 「从轻到重」 (#483).
///
/// | | | 為什麼 |
/// | --- | --- | --- |
/// | `[!NOTE]` | 藍 八九品 | 記一筆 |
/// | `[!TIP]` | 綠 六七品 | 幫得上忙 |
/// | `[!IMPORTANT]` | 紫 一三品 | 不知道會辦不成 |
/// | `[!WARNING]` | 黃 皇室 | 有風險，現在就看 |
/// | `[!CAUTION]` | 朱 | 會出事 |
///
/// Warning: **朱 is not a rank here.** It is 四五品 on the robe chart and the last of
/// these all the same: red for the worst thing is the one convention nobody has
/// to learn, and in this editor 朱 already means 這裏不對 — a merge conflict's
/// markers, a footnote's number, a row with the wrong number of columns. Two
/// colours both meaning that is neither of them meaning it.
fn wash_of(callout: yumete_core::markdown::Callout) -> crate::theme::Accent {
    use crate::theme::Accent;
    use yumete_core::markdown::Callout;
    match callout {
        Callout::Note => Accent::Azure,
        Callout::Tip => Accent::Green,
        Callout::Important => Accent::Purple,
        Callout::Warning => Accent::Amber,
        Callout::Caution => Accent::Mark,
    }
}

/// **How `[editor] selection_highlight` matches**, from its two companions.
/// A case word the config did not know was already refused on loading, so
/// anything else here is the factory's `respect`.
pub(crate) fn copy_rule(config: &Config) -> yumete_core::editor::CopyRule {
    yumete_core::editor::CopyRule {
        case: yumete_core::editor::CopyCase::parse(&config.editor.selection_highlight_case)
            .unwrap_or_default(),
        glyphs: config.editor.selection_highlight_glyphs,
    }
}

/// **Whitespace marks on this page** (`[editor] whitespace`): which blanks
/// wear one, the glyph a space and a tab's first cell take, and the drawn
/// selections the `selection` mode marks inside. Off in a pane only being
/// read, as the selection's copies are.
pub(crate) struct BlankMarks {
    pub show: yumete_core::whitespace::Show,
    pub space: char,
    pub tab: char,
    pub selected: Vec<(usize, usize)>,
}

impl BlankMarks {
    /// From the config, with the selections drawn on this page. A glyph the
    /// running width setting would draw in other than one cell falls back to
    /// the factory's, as the indent guide's does.
    pub(crate) fn of(config: &Config, peek: bool, selected: Vec<(usize, usize)>) -> Self {
        let glyph = |written: &str, factory: char| match (
            yumete_cjk::str_width(written),
            written.chars().next(),
        ) {
            (1, Some(c)) if written.chars().count() == 1 => c,
            _ => factory,
        };
        let show = match peek {
            true => yumete_core::whitespace::Show::Off,
            false => {
                yumete_core::whitespace::Show::parse(&config.editor.whitespace).unwrap_or_default()
            }
        };
        BlankMarks {
            show,
            space: glyph(&config.editor.whitespace_space_character, '\u{22c5}'),
            tab: glyph(&config.editor.whitespace_tab_character, '\u{21e5}'),
            selected,
        }
    }

    /// **The selections the `selection` mode marks inside**: the primary
    /// when it is grown or while `v` is on, where a selection of one
    /// character is still one the reader made, and the secondaries. A bare
    /// cursor outside `v` marks nothing. A peek marks no blanks at all
    /// ([`Self::of`]).
    pub(crate) fn selections(
        editor: &Editor,
        has_selection: bool,
        primary: (usize, usize),
        secondary: &[(usize, usize)],
    ) -> Vec<(usize, usize)> {
        let chosen = has_selection || (editor.is_extending() && editor.mode() == Mode::Normal);
        chosen
            .then_some(primary)
            .into_iter()
            .chain(secondary.iter().copied())
            .collect()
    }

    /// The blanks of `from..to` on `line` to mark, as rope indices.
    pub(crate) fn on(
        &self,
        rope: &yumete_core::Rope,
        line: usize,
        from: usize,
        to: usize,
    ) -> Vec<usize> {
        yumete_core::whitespace::marks(rope, line, from, to, self.show, &self.selected)
    }
}

/// **The style a heading of `level` is written in**: the theme's colour for
/// that level where it has one a level, its one heading colour otherwise,
/// and bold either way.
pub(crate) fn heading_style(level: usize, ink: crate::theme::Palette) -> Style {
    let level = level.clamp(1, 6);
    let own = match ink.borrowed() {
        true => Some(
            ink.pinned(|p| p.headings[level - 1])
                .unwrap_or_else(|| ink.text()),
        ),
        false => ink.prose(|p| p.headings[level - 1]),
    };
    match own {
        Some(colour) => Style::default().fg(colour).add_modifier(Modifier::BOLD),
        None => markup_style(yumete_core::markdown::Kind::Heading, ink),
    }
}

/// How a whole row is set, given the block its line belongs to.
///
/// Blocks colour the *row*, inline runs colour the characters, and the two
/// compose — a bold word inside a `::: warning` keeps its bold and gains the
/// container's ground.
pub(crate) fn block_style(
    block: yumete_core::markdown::Block,
    ink: crate::theme::Palette,
) -> Option<Style> {
    use yumete_core::conflict::Side;
    use yumete_core::markdown::Block;
    // **The four callouts are four 品色** (#459), in the order the ranks
    // themselves run — 從輕到重:
    //
    //   note 藍（八九品） · tip 綠（六七品） · warning 紫（一三品） · danger 朱
    //
    // Warning: **Hue, not grey.** Four greys 1.4–2.4 ΔE apart are below the
    // threshold at which two flat grounds can be told apart at all. What
    // tells them apart here is hue, held at a fixed distance off the page by
    // [`Palette::washed`]: the distance says 「這是一塊」 and the hue says
    // 「哪一塊」.
    //
    // Warning: **朱 stays at the bottom**, though the ranks would put 紫 there. It is
    // the only colour in this editor with an existing hard meaning — a merge
    // conflict's markers, a footnote's number, a row with the wrong number of
    // columns — and two colours both meaning 「這裏不對」 is neither of them
    // meaning it. Red as the worst thing is also the one convention nobody has
    // to learn.
    let band = || Some(Style::default().bg(ink.at(yumete_config::rung::BAND)));
    match block {
        // A note running over several lines has its ink from its runs, and no
        // ground: a one-line note has none either (#288).
        // A borrowed theme's list item takes its `markup.list` colour, which
        // Monokai gives the whole item.
        Block::Item { .. } if ink.borrowed() => {
            ink.pinned(|p| p.list_text).map(|c| Style::default().fg(c))
        }
        // Display maths over several lines has its ink from its runs, the
        // same as the one-line form.
        Block::Prose
        | Block::Heading(_)
        | Block::Item { .. }
        | Block::Comment { .. }
        | Block::Math { .. } => None,
        // An aside is a block on the page because it is a block on paper.
        // **A table is a block too** (#270): a shape on the page with no
        // ground under it would make a table in a chapter read as prose that
        // happens to have `|` in it. The same rung as the fence and the
        // quote: 「這裏是一塊」 is the whole message, and the cell tint a grid
        // draws (#212, #229) is patched onto this rather than instead of it.
        // 六至七品: a quotation is another voice. 一至三品 for a fence, the
        // same rank as the 行内 form: it is a literal that happens to be
        // several lines long.
        //
        // The ground stays only when `:theme-fill` asks for it — 「>」 is drawn
        // on every line of a quote and a fence has its own ``` — **except
        // inside a `:::`**, where the callout's own wash has to carry on
        // underneath or the block is cut in half (#468).
        // A borrowed theme's quote is its `markup.quote`, and its fence is the
        // text colour — One Dark Pro has no rule for a fence's body.
        Block::Quote { inside } if ink.borrowed() => {
            let style = inked(
                ink.pinned(|p| p.quote).unwrap_or_else(|| ink.green()),
                inside,
                ink,
            );
            Some(match ink.pinned_says(|p| p.quote_italic) {
                true => style.add_modifier(Modifier::ITALIC),
                false => style,
            })
        }
        Block::Code { inside } if ink.borrowed() => Some(inked(
            ink.pinned(|p| p.plain).unwrap_or_else(|| ink.text()),
            inside,
            ink,
        )),
        Block::Quote { inside } => Some(inked(ink.green(), inside, ink)),
        Block::Code { inside } => Some(inked(ink.purple(), inside, ink)),
        // A callout keeps its ground whatever `:theme-fill` says: 「這是一塊」
        // is half of what it has to say, and it has no marker of its own on
        // every line the way a quote and a fence do.
        Block::Container(callout) => Some(Style::default().bg(ink.washed(wash_of(callout)))),
        // **A table is read across, so the rows are banded alternately** — one
        // row's cells must be tellable from the next's, and in 縱書 a cell that
        // wraps to three lines is unreadable without it. The header takes the
        // rung the panels' own headers take; the body alternates either side of
        // the page, which is a difference the eye finds and does not read.
        //
        // Grounds, not hues: this has to survive a 16-colour terminal and a
        // light page, and it must not spend one of the four 品色 on a shape.
        // The ground is [`table_row_depth`]'s, for every renderer; the header's
        // ink is 金, which is what this palette has always called a table's
        // header row — the same colour the panels label a column with.
        Block::Table { nth, inside } => {
            // Inside a `:::` the two grounds stack: the callout's wash is what
            // the row's *width* is painted with (it is the callout that runs to
            // the edge), and the table's own band goes over it under the row's
            // own characters — see the fill in `draw_horizontal`.
            let under = match inside {
                Some(callout) => Style::default().bg(ink.washed(wash_of(callout))),
                None => Style::default(),
            };
            let beneath = under.bg.unwrap_or(ink.paper());
            let ground = match table_row_depth(nth) {
                Some(depth) => under.bg(ink.over(beneath, depth)),
                None => under,
            };
            Some(match nth {
                0 => ground.fg(ink.gold()),
                1 => ground.fg(ink.furniture()),
                _ => ground,
            })
        }
        // Metadata and scene breaks are furniture, not writing.
        Block::FrontMatter | Block::Rule | Block::FootnoteDef => {
            Some(Style::default().fg(ink.furniture()))
        }
        // **A merge conflict is two grounds and a warning** (#249). The two
        // sides have to be told apart at a glance and there are exactly two of
        // them, so this is the one place hue is doing real work: ours on the
        // same quiet band every other block sits on, theirs on 金 — 「這不是正
        // 文」 — which is as far from a grey band as this palette goes without
        // reaching for 朱. 朱 is kept for the markers themselves, because an
        // unresolved conflict is the definition of 這裏不對. The ancestor is
        // furniture: it is what nobody wrote, only what both sides left.
        Block::Conflict(None) => Some(Style::default().fg(ink.mark())),
        Block::Conflict(Some(Side::Ours)) => band(),
        Block::Conflict(Some(Side::Theirs)) => Some(Style::default().bg(ink.wash())),
        Block::Conflict(Some(Side::Base)) => Some(Style::default().fg(ink.furniture())),
    }
}
