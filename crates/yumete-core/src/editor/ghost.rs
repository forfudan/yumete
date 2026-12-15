//! **灰字: the rest of the sentence, guessed.**
//!
//! When the writer stops typing in Insert mode, a local model is asked how the
//! sentence goes on, and its answer stands in grey after the caret. It is not
//! in the file: it is a run of [virtual text](crate::drawn) of its own ink,
//! [`Ink::Ghost`](crate::drawn::Ink::Ghost), measured like every other run so
//! the wrap, the caret and the mouse see the same page. The keys, after the
//! reader's `[keys.insert]` and the completion panel have had theirs:
//!
//! | key | does |
//! | --- | --- |
//! | `Tab` | writes in the guess, as much as is drawn |
//! | `→` (`↓` in 縱書) | writes it in to the next clause mark, keeps the rest |
//! | typing its next character | types it; the guess keeps the rest |
//! | anything else | puts the guess away, then does what it does |
//!
//! While no guess is drawn `Tab` and `→` are what they always are.
//!
//! **The core never asks the model.** The front end owns the timer and the
//! connection: after a pause it calls [`Editor::ghost_request`], sends the
//! prompt, and hands the answer back with [`Editor::offer_ghost`], which drops
//! an answer for a state the writer has left ([`GhostKey`]) and cuts it with
//! [`cut_ghost`]. Warning: **the input method is the front end's to check**:
//! the core cannot see whether a code is being composed, and a guess asked for
//! under a half-typed code would be drawn beside the candidate.
//!
//! **One guess, valid for one state.** It belongs to the buffer, the revision
//! and the caret it was made for, and anything that changes one of them puts it
//! away — an edit anywhere, undo, a click, another buffer, leaving Insert —
//! without each of those having to know a guess exists. Only the three keys
//! above, and an input method's commit of the guess's own next characters,
//! carry it on to the new state.

use super::*;
use crate::drawn::{Ink, Run};
use crate::markdown::{Block, Kind};

/// How much text before the caret a prompt carries when the front end does
/// not say: a few paragraphs, which is what a continuation needs and what a
/// small local model reads quickly.
pub const GHOST_PROMPT_CHARS: usize = 1500;

/// How much text after the caret a request carries for a model that fills
/// in the middle: enough for it to see where the passage goes next.
pub const GHOST_SUFFIX_CHARS: usize = 500;

/// The longest answer kept whole when it has no mark to cut at: a few words
/// are a guess, and a long run with no punctuation is a model that lost the
/// thread.
const SHORT_GUESS: usize = 20;

/// The marks that end a sentence wherever they stand.
const SENTENCE_ENDS: &[char] = &['。', '！', '？', '…'];

/// The ASCII marks that end a sentence only before a space or the end:
/// `3.14` and `e.g.,` are not ends.
const ASCII_ENDS: &[char] = &['!', '?', '.'];

/// The marks inside a sentence that a guess may be cut after.
const CLAUSE_MARKS: &[char] = &['，', '；', '：', '、'];

/// What closes a quotation or a bracket — what may stand after the caret
/// without the caret being anywhere but the end of the writing, and what goes
/// with the mark before it when a guess is cut.
const CLOSERS: &[char] = &[
    '”', '’', '」', '』', '）', '》', '】', '〕', '〉', '］', '｝', '﹂', '﹄', ')', ']', '}', '"',
    '\'',
];

/// The openers of the closers that come in pairs, to tell a quotation the
/// guess opens and closes itself from the one the caret is already inside.
const OPENERS: &[(char, char)] = &[
    ('“', '”'),
    ('‘', '’'),
    ('「', '」'),
    ('『', '』'),
    ('（', '）'),
    ('《', '》'),
    ('【', '】'),
    ('〔', '〕'),
    ('〈', '〉'),
    ('［', '］'),
    ('｛', '｝'),
    ('﹁', '﹂'),
    ('﹃', '﹄'),
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
];

/// **Which state a guess was asked for**: the buffer, its revision and the
/// caret. An answer that arrives for any other is about text the writer has
/// moved on from, and is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GhostKey {
    buffer: u64,
    revision: u64,
    head: usize,
}

/// **A request the front end may send now** ([`Editor::ghost_request`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhostAsk {
    /// The state it is about; hand it back with the answer.
    pub key: GhostKey,
    /// The text before the caret the model continues.
    pub prompt: String,
    /// Where the prompt starts, as a character of the buffer. It stays put
    /// while the writer types on in the same paragraph, so a server that
    /// caches prompts reuses what it read last time.
    pub from: usize,
    /// What stands after the caret on its line: closing marks and spaces,
    /// or nothing.
    pub after: String,
    /// The text after the caret, for a model that fills in the middle;
    /// `None` when it was not asked for.
    pub suffix: Option<String>,
}

/// The guess standing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ghost {
    text: String,
    key: GhostKey,
    /// Its first character is being typed by the key in hand: settled once
    /// the key is done ([`Editor::settle_the_ghost`]).
    typed_through: bool,
}

/// **The part of a model's answer worth drawing**, or `None`.
///
/// One sentence at most: up to its end and the closing marks after it. With no
/// end, up to the last clause mark; with neither, the answer only if it is
/// short. Never past a line break, never ending in spaces, and never past
/// the mark that closes what the caret is inside ([`before_the_closer`]): the
/// closing 」 already after the caret is not written twice.
pub fn cut_ghost(raw: &str, after: &str) -> Option<String> {
    let line = raw.split(['\n', '\r']).next().unwrap_or("");
    let line = before_the_closer(line, after);
    let chars: Vec<char> = line.chars().collect();
    let kept: String = match sentence_end(&chars) {
        Some(end) => chars[..end].iter().collect(),
        None => match chars.iter().rposition(|c| CLAUSE_MARKS.contains(c)) {
            Some(at) => chars[..=at].iter().collect(),
            None if chars.len() <= SHORT_GUESS => line.to_string(),
            None => return None,
        },
    };
    let kept = kept.trim_end();
    if kept.trim().is_empty() || after.trim_start().starts_with(kept) {
        return None;
    }
    Some(kept.to_string())
}

/// **The guess up to the mark that closes what the caret is inside**: with
/// `after` beginning with a closing mark, the guess stops before its first
/// mark of that kind that it did not open itself (`走吧。」` before `」` is
/// `走吧。`), so taking it never writes the closer a second time. An
/// apostrophe between letters is no closing quote.
fn before_the_closer<'a>(line: &'a str, after: &str) -> &'a str {
    let Some(closer) = after
        .trim_start()
        .chars()
        .next()
        .filter(|c| CLOSERS.contains(c))
    else {
        return line;
    };
    let opener = OPENERS.iter().find(|(_, c)| *c == closer).map(|(o, _)| *o);
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut depth = 0usize;
    for (i, &(at, c)) in chars.iter().enumerate() {
        if Some(c) == opener {
            depth += 1;
        } else if c == closer {
            let letter = |j: Option<usize>| {
                j.and_then(|j| chars.get(j))
                    .is_some_and(|&(_, c)| c.is_alphanumeric())
            };
            if matches!(c, '\'' | '’') && letter(i.checked_sub(1)) && letter(Some(i + 1)) {
                continue;
            }
            match depth {
                0 => return &line[..at],
                _ => depth -= 1,
            }
        }
    }
    line
}

/// Whether `chars[i]` ends a sentence.
fn ends_a_sentence(chars: &[char], i: usize) -> bool {
    let c = chars[i];
    if SENTENCE_ENDS.contains(&c) {
        return true;
    }
    ASCII_ENDS.contains(&c)
        && chars
            .get(i + 1)
            .is_none_or(|&n| n.is_whitespace() || CLOSERS.contains(&n))
}

/// Past the first mark in `chars` that `ends` says ends something, the rest of
/// its run (`……`, `！？`) and the closing marks after it; `None` with no such
/// mark.
fn past_the_mark(chars: &[char], ends: impl Fn(&[char], usize) -> bool) -> Option<usize> {
    let at = (0..chars.len()).find(|&i| ends(chars, i))?;
    let mut end = at + 1;
    while end < chars.len() && (SENTENCE_ENDS.contains(&chars[end]) || ends(chars, end)) {
        end += 1;
    }
    while end < chars.len() && CLOSERS.contains(&chars[end]) {
        end += 1;
    }
    Some(end)
}

/// Past the first sentence end in `chars`.
fn sentence_end(chars: &[char]) -> Option<usize> {
    past_the_mark(chars, ends_a_sentence)
}

/// **How much of a guess `→` writes in**: to the next mark that ends a clause
/// or a sentence, with what closes after it — or all of it. An ASCII comma,
/// semicolon or colon ends a clause before a space, as in English.
fn clause_len(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let ends = |chars: &[char], i: usize| {
        let ascii = matches!(chars[i], ',' | ';' | ':')
            && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        CLAUSE_MARKS.contains(&chars[i]) || ascii || ends_a_sentence(chars, i)
    };
    past_the_mark(&chars, ends).unwrap_or(chars.len())
}

/// Whether a line, or what is left of it, holds nothing but spaces.
fn blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// **The prompt with its paragraphs on one line each**: a line break inside a
/// paragraph, as a file wrapped at a fixed width has at the end of every
/// line, becomes a space, or nothing between two wide characters. A model
/// shown wrapped text goes on with a line break at the end of a line, and a
/// line break ends the guess before it has a word. A break after the end of
/// a sentence stays, so text written a paragraph to a line keeps its
/// paragraphs; so does one before a line that starts a block — a list item,
/// a quote, a table row, a heading, a fence — and one after a heading or a
/// hard break.
fn unwrapped(text: &str) -> String {
    let starts_a_block = |line: &str| {
        let t = line.trim_start();
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        let after_digits = &t[digits..];
        t.starts_with(['#', '>', '|'])
            || t.starts_with("```")
            || t.starts_with("~~~")
            || t.starts_with("$$")
            || ["- ", "* ", "+ "].iter().any(|m| t.starts_with(m))
            || (digits > 0 && (after_digits.starts_with(". ") || after_digits.starts_with(") ")))
    };
    let ends_its_sentence = |line: &str| {
        let chars: Vec<char> = line.trim_end().chars().collect();
        let last = chars.iter().rposition(|c| !CLOSERS.contains(c));
        last.is_some_and(|i| ends_a_sentence(&chars[..=i], i))
    };
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        if i == 0 {
            out.push_str(line);
            continue;
        }
        let before = lines[i - 1];
        let joins = !blank(before)
            && !blank(line)
            && !before.trim_start().starts_with('#')
            && !before.ends_with("  ")
            && !before.ends_with('\\')
            && !ends_its_sentence(before)
            && !starts_a_block(line);
        if !joins {
            out.push('\n');
            out.push_str(line);
            continue;
        }
        let kept = out.trim_end_matches([' ', '\t']).len();
        out.truncate(kept);
        let line = line.trim_start();
        let wide = |c: Option<char>| c.is_some_and(|c| yumete_cjk::char_width(c) == 2);
        if !(wide(out.chars().last()) && wide(line.chars().next())) {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

impl Editor {
    /// **The state now**, as an answer must find it to be drawn.
    pub fn ghost_key(&self) -> GhostKey {
        let buffer = self.current_buffer();
        GhostKey {
            buffer: buffer.id(),
            revision: buffer.revision(),
            head: self.sel.head(),
        }
    }

    /// **The guess, if one is drawn after the caret.**
    pub fn ghost(&self) -> Option<&str> {
        self.ghost_standing().map(|g| g.text.as_str())
    }

    /// **Put `text` after the caret as the guess**, in place of any other.
    ///
    /// As it is: [`Self::offer_ghost`] is the door for a model's answer, which
    /// it checks and cuts first.
    pub fn set_ghost(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.ghost = (!text.is_empty()).then(|| Ghost {
            text,
            key: self.ghost_key(),
            typed_through: false,
        });
    }

    /// **Put the guess away.**
    pub fn clear_ghost(&mut self) {
        self.ghost = None;
    }

    /// **Whether a pause asks for a guess** (`:ghost-text`). `ghost_text_ask`
    /// asks either way.
    pub fn ghost_text_on(&self) -> bool {
        self.ghost_text
    }

    /// Turn the asking after a pause on or off, as `[ghost_text] on` and
    /// `:ghost-text` say. Turning it off puts a guess away.
    pub fn set_ghost_text_on(&mut self, on: bool) {
        if self.ghost_text && !on {
            self.clear_ghost();
        }
        self.ghost_text = on;
    }

    /// `ghost_text_ask`: a guess wanted now, without the pause.
    pub(super) fn wish_for_a_ghost(&mut self) {
        self.ghost_wished = true;
    }

    /// **Whether the writer asked for a guess now**, taken: the front end
    /// asks ([`Self::ghost_request`]) once for each.
    pub fn take_ghost_wish(&mut self) -> bool {
        std::mem::take(&mut self.ghost_wished)
    }

    /// **A model's answer to `ask`**: cut ([`cut_ghost`]) and drawn, if the
    /// writer is still where it was asked and a guess may still be shown
    /// there. Whether it was.
    pub fn offer_ghost(&mut self, ask: &GhostAsk, raw: &str) -> bool {
        if ask.key != self.ghost_key() || self.ghost_spot().is_none() {
            return false;
        }
        match cut_ghost(raw, &ask.after) {
            Some(text) => {
                self.set_ghost(text);
                true
            }
            None => false,
        }
    }

    /// **Whether a guess may be asked for now, and what to ask.**
    ///
    /// Only while writing prose at the end of what is written: Insert mode,
    /// one caret, no overwriting, no completion panel; at the end of the line
    /// or before nothing but closing marks and spaces, with writing before
    /// the caret on its line; and not in front matter, code, a table or maths.
    /// The prompt is the text before the caret by whole paragraphs, from a
    /// heading at most, up to `max_chars` ([`GHOST_PROMPT_CHARS`] is the
    /// usual). With `suffix_chars` the text after the caret goes too, up to
    /// that many characters ([`GHOST_SUFFIX_CHARS`] is the usual); without
    /// it none is read.
    ///
    /// `None` too while a guess stands: it is the answer for this state.
    ///
    /// Warning: **the front end must also check that no code is being
    /// composed**, which the core cannot see.
    pub fn ghost_request(&self, max_chars: usize, suffix_chars: Option<usize>) -> Option<GhostAsk> {
        // A guess already standing here is the answer.
        if self.ghost_standing().is_some() {
            return None;
        }
        let (line, after) = self.ghost_spot()?;
        let (from, prompt) = self.ghost_prompt(line, max_chars.max(1));
        Some(GhostAsk {
            key: self.ghost_key(),
            prompt: unwrapped(&prompt),
            from,
            after,
            suffix: suffix_chars.map(|max| self.ghost_suffix(line, max)),
        })
    }

    /// The caret's line and what stands after the caret on it, where a guess
    /// may be shown; `None` anywhere else. See [`Self::ghost_request`].
    fn ghost_spot(&self) -> Option<(usize, String)> {
        use crate::syntax::Syntax;
        if self.mode != Mode::Insert
            || self.sel.is_plural()
            || self.overwriting
            || self.grid_has_the_pane()
            || self.completion_open()
        {
            return None;
        }
        let syntax = self.syntax();
        if !matches!(syntax, Syntax::Markdown | Syntax::Typst | Syntax::Text) {
            return None;
        }
        let line = self.cursor_line();
        if self.line_is_too_long(line) || self.table_here() {
            return None;
        }
        let text = self.line_text(line)?;
        let text = text.trim_end_matches(['\n', '\r']);
        let column = self.cursor_column();
        let before: String = text.chars().take(column).collect();
        let after: String = text.chars().skip(column).collect();
        if blank(&before)
            || !after
                .chars()
                .all(|c| c.is_whitespace() || CLOSERS.contains(&c))
        {
            return None;
        }
        if matches!(
            self.scanned_block(line),
            Block::FrontMatter | Block::Code { .. } | Block::Math { .. } | Block::Table { .. }
        ) {
            return None;
        }
        if self.in_toml_front_matter(line) || self.ghost_in_code(line, column, &before) {
            return None;
        }
        Some((line, after))
    }

    /// Whether the panel of words, paths or references is open.
    fn completion_open(&self) -> bool {
        self.offers_here().is_some() || self.reference_open()
    }

    /// Whether `line` is inside `+++` front matter, which the block scanner
    /// does not read.
    fn in_toml_front_matter(&self, line: usize) -> bool {
        if self.syntax() != crate::syntax::Syntax::Markdown {
            return false;
        }
        let rope = self.current_buffer().rope();
        let fence = |l: usize| rope.line(l).to_string().trim() == "+++";
        if !fence(0) {
            return false;
        }
        (1..rope.len_lines())
            .find(|&l| fence(l))
            .is_some_and(|close| line <= close)
    }

    /// Whether the caret at `column` of `line` is in code or maths that runs
    /// along a line: a span of either, one opened and not yet closed, a
    /// Markdown block indented as code, or Typst code.
    fn ghost_in_code(&self, line: usize, column: usize, before: &str) -> bool {
        use crate::syntax::Syntax;
        match self.syntax() {
            Syntax::Typst => return self.typst_code_at(self.sel.head()),
            Syntax::Markdown => {}
            _ => return false,
        }
        let within = |s: &crate::markdown::Span| s.start <= column && column <= s.end;
        if self
            .markup_runs(line)
            .iter()
            .any(|s| matches!(s.kind, Kind::Code | Kind::Math) && within(s))
        {
            return true;
        }
        // An opener with no closer yet: the span is still being typed.
        let open = |mark: char| {
            let mut escaped = false;
            let mut n = 0;
            for c in before.chars() {
                if c == mark && !escaped {
                    n += 1;
                }
                escaped = c == '\\' && !escaped;
            }
            n % 2 == 1
        };
        open('$') || open('`') || self.indented_as_code(line)
    }

    /// Whether `line` is in a Markdown code block made by indenting: four
    /// spaces or a TAB, on every line back to a blank one. A line that comes
    /// after writing with no blank between goes on that paragraph instead.
    fn indented_as_code(&self, line: usize) -> bool {
        let rope = self.current_buffer().rope();
        let indented = |l: usize| {
            let text = rope.line(l);
            text.chars().next() == Some('\t')
                || (text.len_chars() >= 4 && text.chars().take(4).all(|c| c == ' '))
        };
        let mut l = line;
        loop {
            if !indented(l) || self.scanned_block(l) != Block::Prose {
                return false;
            }
            if l == 0 || blank(&rope.line(l - 1).to_string()) {
                return true;
            }
            l -= 1;
        }
    }

    /// **The prompt**: where it starts, and the text from there to the caret.
    ///
    /// Whole paragraphs back from the caret's, while they fit in `max` and
    /// until a heading, which goes in, or front matter, which does not. A
    /// paragraph of its own longer than `max` is cut from the end — at a
    /// point that moves in steps of a quarter of `max` and then on to the
    /// next sentence, so typing on does not move the start with every
    /// character, and a server keeps the prompt it has read.
    fn ghost_prompt(&self, line: usize, max: usize) -> (usize, String) {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let text_of = |l: usize| rope.line(l).to_string();
        let heading = |l: usize| matches!(self.scanned_block(l), Block::Heading(_));
        let front =
            |l: usize| self.scanned_block(l) == Block::FrontMatter || self.in_toml_front_matter(l);
        // The paragraph ending at `bottom`: its first line, and whether that is
        // a heading.
        let paragraph = |bottom: usize| {
            let mut top = bottom;
            let mut titled = heading(bottom);
            while !titled && top > 0 {
                let up = top - 1;
                if blank(&text_of(up)) || front(up) {
                    break;
                }
                top = up;
                titled = heading(up);
            }
            (top, titled)
        };
        let (mut top, mut titled) = paragraph(line);
        let mut from = rope.line_to_char(top);
        let own = head - from;
        if own > max {
            let step = (max / 4).max(1);
            let cut = (own - max).div_ceil(step) * step;
            let tail: Vec<char> = rope.slice(from + cut..head).chars().collect();
            let skip = sentence_end(&tail[..tail.len().min(step)])
                .filter(|&n| n < tail.len())
                .unwrap_or(0);
            let from = from + cut + skip;
            return (from, rope.slice(from..head).to_string());
        }
        while !titled && top > 0 {
            let mut bottom = top - 1;
            while bottom > 0 && blank(&text_of(bottom)) {
                bottom -= 1;
            }
            if blank(&text_of(bottom)) || front(bottom) {
                break;
            }
            let (up, up_titled) = paragraph(bottom);
            let start = rope.line_to_char(up);
            if head - start > max {
                break;
            }
            (top, titled, from) = (up, up_titled, start);
        }
        (from, rope.slice(from..head).to_string())
    }

    /// **The text after the caret**, for a model that fills in the middle.
    ///
    /// The rest of the caret's paragraph and the paragraphs after it, whole
    /// while they fit in `max`, up to a heading, which does not go in: the
    /// next section is about something else. The caret's own paragraph
    /// longer than `max` is cut at `max`. Spaces and line ends at its end
    /// are left off.
    fn ghost_suffix(&self, line: usize, max: usize) -> String {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let reach = head + max;
        let mut end = rope.len_chars().min(reach);
        let mut cut = None;
        for l in line + 1..rope.len_lines() {
            let start = rope.line_to_char(l);
            if start > reach {
                break;
            }
            if matches!(self.scanned_block(l), Block::Heading(_)) {
                end = start;
                cut = None;
                break;
            }
            if blank(&rope.line(l).to_string()) {
                cut = Some(start);
            }
        }
        // More than fits: back to the last paragraph that does, if any.
        if end == reach && rope.len_chars() > reach {
            end = cut.unwrap_or(reach);
        }
        rope.slice(head..end).to_string().trim_end().to_string()
    }

    /// The guess, if it is still about the state it was made for and may
    /// still be drawn.
    fn ghost_standing(&self) -> Option<&Ghost> {
        let ghost = self.ghost.as_ref()?;
        (self.mode == Mode::Insert
            && !self.sel.is_plural()
            && ghost.key == self.ghost_key()
            && !self.completion_open())
        .then_some(ghost)
    }

    /// **A key, while a guess is drawn**: whether the guess took it. Every
    /// key but its own three puts the guess away and goes on as it would.
    pub(super) fn ghost_takes_key(&mut self, key: Key) -> bool {
        let Some(text) = self.ghost_standing().map(|g| g.text.clone()) else {
            self.ghost = None;
            return false;
        };
        let forward = match self.layout() {
            Layout::Vertical => Key::Down,
            _ => Key::Right,
        };
        // **Only what is drawn is written**: a wrapped row may show part of
        // the guess, and the rest is kept for the row the caret goes on to.
        let drawn = self.ghost_drawn(self.cursor_line());
        let shown = !drawn.is_empty();
        match key {
            Key::Tab if shown => self.take_ghost(drawn.chars().count(), key),
            key if key == forward && shown => self.take_ghost(clause_len(&drawn), key),
            // Typed as any character is; settled once the key is done.
            Key::Char(c) if text.starts_with(c) => {
                if let Some(ghost) = self.ghost.as_mut() {
                    ghost.text.drain(..c.len_utf8());
                    ghost.typed_through = true;
                }
                return false;
            }
            _ => {
                self.ghost = None;
                return false;
            }
        }
        true
    }

    /// Write the guess's first `n` characters in, as typing would, and keep
    /// the rest after the caret.
    fn take_ghost(&mut self, n: usize, key: Key) {
        let Some(ghost) = self.ghost.take() else {
            return;
        };
        let took: String = ghost.text.chars().take(n).collect();
        let rest: String = ghost.text.chars().skip(n).collect();
        self.insert_recording.push_str(&took);
        self.insert_str(&took);
        // **A macro holds what was written, not the key**: played back there
        // is no guess for `Tab` to take.
        let recorded = !self.replaying
            && !self.expanding_alias
            && !self.repeating_edit
            && self.binding_depth == 0;
        if let Some(keys) = self.recording.as_mut().filter(|_| recorded) {
            if keys.last() == Some(&key) {
                keys.pop();
            }
            self.record_typed_text(&took);
        }
        // **So does what `.` plays**, as for a word the completion panel
        // wrote ([`Self::rerecord_keys`]): replayed, `Tab` would indent.
        if !self.repeating_edit && !self.expanding_alias {
            if self.edit_keys.last() == Some(&key) {
                self.edit_keys.pop();
            }
            self.edit_keys.extend(Self::literal_keys(&took));
        }
        self.set_ghost(rest);
    }

    /// **After every key**: the guess goes on to the state the key left only
    /// when the key typed its next character there; anything else that moved
    /// the state puts it away, so it cannot come back when the caret does.
    pub(super) fn settle_the_ghost(&mut self) {
        let now = self.ghost_key();
        let Some(ghost) = self.ghost.as_mut() else {
            return;
        };
        if std::mem::take(&mut ghost.typed_through) {
            let typed = now.buffer == ghost.key.buffer && now.head == ghost.key.head + 1;
            if !typed || ghost.text.is_empty() {
                self.ghost = None;
                return;
            }
            ghost.key = now;
        }
        if self.ghost_standing().is_none() {
            self.ghost = None;
        }
    }

    /// **After an input method's commit**: `ghost` was standing before it.
    /// A commit of the guess's own next characters, written where it stood,
    /// leaves the rest; any other puts it away.
    pub(super) fn ghost_after_commit(&mut self, ghost: Option<Ghost>, text: &str) {
        let now = self.ghost_key();
        self.ghost = ghost.and_then(|g| {
            let rest = g.text.strip_prefix(text)?;
            let wrote = self.mode == Mode::Insert
                && now.buffer == g.key.buffer
                && now.head == g.key.head + text.chars().count();
            (wrote && !text.is_empty() && !rest.is_empty()).then(|| Ghost {
                text: rest.to_string(),
                key: now,
                typed_through: false,
            })
        });
    }

    /// The guess as it stood before a commit, for [`Self::ghost_after_commit`].
    pub(super) fn ghost_before_commit(&self) -> Option<Ghost> {
        self.ghost_standing().cloned()
    }

    /// **The guess's run on `line`**, if it stands there and the page is one
    /// it can be drawn on — the inline candidate's page: no prompt, no grid,
    /// one caret. `others` is everything else drawn on the line.
    pub(super) fn ghost_run(&self, line: usize, others: &[Run]) -> Option<Run> {
        let ghost = self.ghost.as_ref()?;
        let rope = self.current_buffer().rope();
        let at = ghost.key.head.min(rope.len_chars());
        if rope.char_to_line(at) != line
            || self.prompt().is_some()
            || self.grid_has_the_pane()
            || self.fold_head(line)
        {
            return None;
        }
        self.ghost_standing()?;
        let column = at - rope.line_to_char(line);
        let text = self.ghost_fitted(line, column, others);
        (!text.is_empty()).then(|| Run::new(column, text, Ink::Ghost))
    }

    /// What of the guess is drawn on the caret's line, or nothing.
    fn ghost_drawn(&self, line: usize) -> String {
        self.drawn_runs_unfolded(line)
            .into_iter()
            .filter(|run| run.ink == Ink::Ghost)
            .map(|run| run.text)
            .collect()
    }

    /// **As much of the guess as fits on the caret's row.**
    ///
    /// A run is carried by the row of the character it stands before, and
    /// never broken onto the next ([`crate::wrap::line_rows_for_caret`]): a
    /// sentence of guess at the end of a long row would run off the page, or
    /// into the page beside it. So a wrapped horizontal page draws the part
    /// that fits, a cell short of the edge so the row owes the caret no
    /// further row; the rest comes into view as it is taken or typed. A 縱
    /// lays a run out a character to a row, and an unwrapped line runs on,
    /// so neither cuts it.
    fn ghost_fitted(&self, line: usize, column: usize, others: &[Run]) -> String {
        let Some(ghost) = self.ghost.as_ref() else {
            return String::new();
        };
        let width = match (self.layout(), self.wrap_width()) {
            (Layout::Horizontal, Some(width)) => width.max(1),
            _ => return ghost.text.clone(),
        };
        let indent = match self.open_line() == Some(line) {
            true => 0,
            false => self.paragraph_indent(),
        };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (ghost.key, &ghost.text, width, indent, line, column, others).hash(&mut hasher);
            hasher.finish()
        };
        if let Some((had, fit)) = self.ghost_fit.borrow().as_ref() {
            if *had == key {
                return fit.clone();
            }
        }
        let fit = self.fit_the_ghost(line, column, &ghost.text, width, indent, others);
        *self.ghost_fit.borrow_mut() = Some((key, fit.clone()));
        fit
    }

    /// [`Self::ghost_fitted`], worked out.
    fn fit_the_ghost(
        &self,
        line: usize,
        column: usize,
        guess: &str,
        width: usize,
        indent: usize,
        others: &[Run],
    ) -> String {
        let Some(text) = self.line_text(line) else {
            return String::new();
        };
        let text = text.trim_end_matches(['\n', '\r']);
        let hidden = self.hidden_on_line(line);
        let drawn = crate::drawn::flat(others);
        let len = text.chars().count();
        let rows =
            crate::wrap::line_rows_for_caret(text, width, &hidden, indent, &drawn, column >= len);
        let Some((nth, &(start, end))) = rows
            .iter()
            .enumerate()
            .rev()
            .find(|(_, &(start, _))| start <= column)
        else {
            return String::new();
        };
        let mut used = 0;
        let mut at = 0;
        for g in yumete_cjk::graphemes(text) {
            let off = hidden.iter().any(|&(a, b)| at >= a && at < b);
            if at >= start && at < end && !off {
                used += yumete_cjk::grapheme_width(g);
            }
            at += g.chars().count();
        }
        used += drawn
            .iter()
            .filter(|(at, _)| *at >= start && (*at < end || (*at == end && end == len)))
            .map(|(_, run)| yumete_cjk::str_width(run))
            .sum::<usize>();
        if nth == 0 && crate::zong::opens_a_paragraph(text) {
            used += indent.min(width.saturating_sub(1));
        }
        let room = width.saturating_sub(used).saturating_sub(1);
        let mut fit = String::new();
        let mut taken = 0;
        for g in yumete_cjk::graphemes(guess) {
            taken += yumete_cjk::grapheme_width(g);
            if taken > room {
                break;
            }
            fit.push_str(g);
        }
        fit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrapped_paragraph_reaches_the_model_on_one_line() {
        assert_eq!(
            unwrapped("the rain fell all\n  night and\nthe roads"),
            "the rain fell all night and the roads"
        );
        assert_eq!(unwrapped("雨下了一\n整夜，路"), "雨下了一整夜，路");
        assert_eq!(unwrapped("雨下了一\r\n整夜，路"), "雨下了一整夜，路");
        assert_eq!(unwrapped("one.\n\ntwo"), "one.\n\ntwo");
        assert_eq!(
            unwrapped("# Title\nfirst\n- item one\n  goes on\n2. next\n> quoted"),
            "# Title\nfirst\n- item one goes on\n2. next\n> quoted"
        );
        assert_eq!(unwrapped("hard  \nbreak"), "hard  \nbreak");
        assert_eq!(unwrapped("他走了。\n她留下，"), "他走了。\n她留下，");
        assert_eq!(unwrapped("「走吧。」\n她說"), "「走吧。」\n她說");
    }

    #[test]
    fn one_sentence_and_what_closes_it() {
        assert_eq!(
            cut_ghost("天色暗了下來。他回到家裏。", ""),
            Some("天色暗了下來。".into())
        );
        assert_eq!(cut_ghost("走吧。」她說。", ""), Some("走吧。」".into()));
        assert_eq!(cut_ghost("真的嗎？！不會吧", ""), Some("真的嗎？！".into()));
        assert_eq!(cut_ghost("然後……什麼都沒有", ""), Some("然後……".into()));
        assert_eq!(cut_ghost("it rained. Then", ""), Some("it rained.".into()));
        assert_eq!(
            cut_ghost("it rained.\" Then", ""),
            Some("it rained.\"".into())
        );
    }

    #[test]
    fn a_point_inside_a_word_is_no_end() {
        assert_eq!(
            cut_ghost("pi is 3.14 or so", ""),
            Some("pi is 3.14 or so".into())
        );
        assert_eq!(cut_ghost("...and then", ""), Some("...and then".into()));
    }

    #[test]
    fn without_an_end_up_to_the_last_clause_mark() {
        assert_eq!(
            cut_ghost("風很大，雨也很大，路上沒有一個行人在走動的樣子", ""),
            Some("風很大，雨也很大，".into())
        );
        assert_eq!(cut_ghost("春、夏、秋", ""), Some("春、夏、".into()));
    }

    #[test]
    fn without_any_mark_only_a_short_answer() {
        assert_eq!(cut_ghost("向前走去", ""), Some("向前走去".into()));
        let long = "一".repeat(SHORT_GUESS + 1);
        assert_eq!(cut_ghost(&long, ""), None);
        assert_eq!(
            cut_ghost(&"一".repeat(SHORT_GUESS), ""),
            Some("一".repeat(SHORT_GUESS))
        );
    }

    #[test]
    fn a_line_break_ends_it() {
        assert_eq!(cut_ghost("向前走去\n第二段。", ""), Some("向前走去".into()));
        assert_eq!(cut_ghost("\n第二段。", ""), None);
    }

    #[test]
    fn nothing_to_draw_is_none() {
        assert_eq!(cut_ghost("", ""), None);
        assert_eq!(cut_ghost("   ", ""), None);
        assert_eq!(cut_ghost("走了  ", ""), Some("走了".into()));
        assert_eq!(cut_ghost(" and so", ""), Some(" and so".into()));
    }

    #[test]
    fn what_already_follows_the_caret_is_no_guess() {
        assert_eq!(cut_ghost("」", "」"), None);
        assert_eq!(cut_ghost("）", " ）"), None);
        assert_eq!(cut_ghost("他說。", "」"), Some("他說。".into()));
    }

    #[test]
    fn a_closer_after_the_caret_is_not_written_twice() {
        assert_eq!(cut_ghost("走吧。」她說。", "」"), Some("走吧。".into()));
        assert_eq!(cut_ghost("走吧。」", "」"), Some("走吧。".into()));
        assert_eq!(cut_ghost("好」", " 」"), Some("好".into()));
        assert_eq!(
            cut_ghost("他叫「阿明」的那個人。」", "」"),
            Some("他叫「阿明」的那個人。".into()),
            "a pair the guess opens itself"
        );
        assert_eq!(
            cut_ghost("it's late.' Then", "'"),
            Some("it's late.".into())
        );
        assert_eq!(cut_ghost("走吧。」", ""), Some("走吧。」".into()));
    }

    #[test]
    fn the_arrow_takes_one_clause() {
        assert_eq!(clause_len("風很大，雨也很大。"), 4);
        assert_eq!(clause_len("好了。」他說"), 4);
        assert_eq!(clause_len("沒有標點"), 4);
        assert_eq!(clause_len("so, then"), 3);
        assert_eq!(clause_len("so then"), 7);
    }
}
