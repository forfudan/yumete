//! Words and paths offered while writing.
//!
//! German and English words are long, so two letters typed offer the words
//! already written in the open files; and a local path in a `[]()` link or in
//! code is completed too. Both are what helix does out of the box (its word
//! completion and path completion), and both reuse the list code completion
//! already has: the float under the caret, Tab, `C-n`/`C-p`, Esc.
//!
//! - **Words** come from every open buffer. Latin words as helix indexes them
//!   (3 to 50 letters): those that start with what was typed first, in the
//!   case typed, then those that hold its letters in order; 漢字 words as
//!   the segmenter cuts them, offered only when longer than what was typed
//!   and starting with it, so what comes up is a name or a phrase of the
//!   project, not one more character. **A simplified character finds its
//!   traditional forms and the other way round** (the glyph sets search
//!   uses): `书` offers `書齋` as it is written in the file.
//! - **Repeated runs of 漢字**: the segmenter cuts a phrase on purpose, so
//!   `长江三角洲` is never one of its words. What the open buffers write at
//!   least twice after the 漢字 being typed is offered with them, the most
//!   written first (`repeated_runs`).
//! - **Which 漢字 are being completed**: the longest tail of the run before
//!   the caret, up to six, that something goes on from — `位于长江` is
//!   completed as `长江`.
//! - **Full pinyin, on `C-n` only**: letters that spell the
//!   first characters of a 漢字 word syllable by syllable offer it, after
//!   the Latin words that start with them, as search reads `shuzhai`. Not
//!   while typing, where Latin words already come up by themselves.
//! - **When**: after `[editor] word_completion` Latin letters (7 by default,
//!   helix's `trigger-length`; `0` off), or after ⌈N/2⌉ 漢字, since a 漢字
//!   word is two to four of them: 7 gives 4, 3 or 4 give 2, 1 or 2 give 1;
//!   the tail completed is that long at least. `C-n` / `C-x` asks at any
//!   length.
//! - **Paths**: a word with a `/` in it, or anything right after `](`, read
//!   relative to the file's own folder — helix's rule, plus the Markdown link.
//!
//! 漢字 only reach here once committed: while the IME is composing, keys are
//! the IME's, and this list never shares the screen with its candidates.

use super::*;

/// **`word` as a completion of `typed`, in the case typed**, or
/// `None` when it does not start with `typed` (case aside).
///
/// vim's `'infercase'`: a lowercase letter typed makes the rest lowercase, so
/// `w` gives `when` even when the buffers only hold `When`; two or more
/// letters typed with no lowercase among them make it uppercase, `WH` →
/// `WHEN`; a lone `W` gives `When`. One change to vim's rule: **a word with a capital after its first letter is a name and is
/// offered as written** — `java` gives `JavaScript`, `ht` gives `HTML`.
fn in_the_case_typed(word: &str, typed: &str) -> Option<String> {
    let mut letters = word.chars();
    for want in typed.chars() {
        let have = letters.next()?;
        if !have.to_lowercase().eq(want.to_lowercase()) {
            return None;
        }
    }
    let rest: String = letters.collect();
    if word.chars().skip(1).any(char::is_uppercase) {
        return Some(word.to_string());
    }
    // `ß` has no capital of its own in common use: it neither breaks a
    // shout nor becomes `SS` in one, as vim's 'infercase' keeps it.
    let lower = |c: char| c.is_lowercase() && c != 'ß';
    let shouting = typed.chars().count() >= 2
        && typed.chars().any(char::is_uppercase)
        && !typed.chars().any(lower);
    Some(match shouting {
        true => {
            let loud: String = rest
                .chars()
                .map(|c| match c {
                    'ß' => "ß".to_string(),
                    c => c.to_uppercase().collect(),
                })
                .collect();
            format!("{typed}{loud}")
        }
        false => format!("{typed}{rest}"),
    })
}

/// **Whether `word` starts with `typed`, any form of each character
/// counting**: `书` starts `書齋`. The typed character is widened,
/// as search widens it, so `发` reaches `髮` and `發` does not.
fn starts_as_typed(word: &str, typed: &str) -> bool {
    let mut letters = word.chars();
    typed.chars().all(|want| {
        letters
            .next()
            .is_some_and(|have| have == want || crate::glyphs::shapes(want).contains(have))
    })
}

/// Words shorter than this are not worth offering (helix's `MIN_WORD_GRAPHEMES`).
const SHORTEST: usize = 3;
/// Nor longer than this (helix's `MAX_WORD_LEN`): a run that long is a hash or
/// a URL, not a word anybody types twice.
const LONGEST: usize = 50;
/// How many the list holds.
const MOST: usize = 50;
/// How far back on the line a word or a path is looked for.
const LOOK_BACK: usize = 200;
/// The longest tail of a run of 漢字 that is completed.
const LONGEST_TAIL: usize = 6;
/// How many 漢字 a repeated run goes on past what was typed, at most.
const RUN_REACH: usize = 8;

/// One buffer's words, kept up to date a line at a time: which lines it has
/// (by hash, with how many of each), and the words those lines hold.
#[derive(Default)]
pub(crate) struct WordIndex {
    revision: Option<u64>,
    lines: HashMap<u64, u32>,
    latin: HashMap<String, u32>,
    han: HashMap<String, u32>,
}

/// The words of one line: Latin, then 漢字. Kept by the line's hash, so an
/// unchanged line is never cut twice, in whichever buffer it is.
pub(crate) type LineWords = (Vec<String>, Vec<String>);

fn latin_letter(c: char) -> bool {
    (c.is_alphanumeric() || c == '_') && !yumete_cjk::is_han(c)
}

impl Editor {
    /// How many Latin letters before the list opens by itself; `0` never.
    pub fn word_completion(&self) -> usize {
        self.word_completion
    }

    /// Set it (`[editor] word_completion`).
    pub fn set_word_completion(&mut self, letters: usize) {
        self.word_completion = letters;
    }

    /// **Offer words or a path at the caret**, if there is anything to offer.
    /// Whether an offering now stands. `by_hand` is `C-n` / `C-x`: any length,
    /// and even with the setting at `0`.
    pub(super) fn offer_from_the_text(&mut self, by_hand: bool) -> bool {
        if self.mode != Mode::Insert {
            return false;
        }
        // **A reference standing open has the panel**: `[[卷一/雨` is a page
        // to link to, not a path or a word, and two lists for one caret would
        // be one too many.
        if self.reference.is_some() || self.reference_offer().is_some() {
            return false;
        }
        let items = match self.path_offers(by_hand) {
            Some(items) => items,
            // Code asks the server, a Typst `#…` as much as a program.
            None if self.writes_code() || self.server_answers_here() => return false,
            None => match self.word_offers(by_hand) {
                Some(items) => items,
                None => return false,
            },
        };
        self.offering = Some(Offering {
            buffer: self.current_buffer().id(),
            at: self.sel.head(),
            items,
            chosen: None,
            prefill: None,
            server: None,
        });
        true
    }

    /// The line up to the caret, at most [`LOOK_BACK`] characters of it, and
    /// the line's number.
    fn before_the_caret(&self) -> (usize, Vec<char>) {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let line = rope.char_to_line(head);
        let from = rope.line_to_char(line).max(head.saturating_sub(LOOK_BACK));
        (line, rope.slice(from..head).chars().collect())
    }

    /// An offer that replaces the last `typed` characters before the caret.
    fn offer_over(&self, line: usize, typed: usize, label: String) -> crate::lsp::Offer {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let text = crate::motion::line_text(rope, line);
        let to = head - rope.line_to_char(line);
        crate::lsp::Offer {
            insert: label.clone(),
            label,
            kind: 0,
            detail: None,
            filter: None,
            deprecated: false,
            replacing: Some(crate::lsp::Replacing {
                line,
                from: crate::problem::utf16_column(&text, to - typed),
                to: crate::problem::utf16_column(&text, to),
            }),
        }
    }

    /// The files and folders a path before the caret can go on to.
    fn path_offers(&self, by_hand: bool) -> Option<Vec<crate::lsp::Offer>> {
        let (line, before) = self.before_the_caret();
        let stops = |c: char| c.is_whitespace() || "\"'`()[]<>{}=,;|".contains(c);
        let start = before.iter().rposition(|&c| stops(c)).map_or(0, |i| i + 1);
        let token: String = before[start..].iter().collect();
        let in_a_link = start >= 2 && before[start - 2..start] == [']', '('];
        if token.contains("://") || token.starts_with('#') {
            return None;
        }
        if !token.contains('/') && !(in_a_link && !token.is_empty()) {
            return None;
        }
        // **A slash alone is not a path** (unlike helix, which lists the root
        // here too): `//` opening a comment, `</` closing a tag and ` / `
        // dividing would list `/`, and Tab after `//` would write
        // `//Applications/` into the file. A path names something
        // (`src/`, `/usr/l`) or starts `./` `../` `~/`; `C-n` still asks.
        let names_something = token.chars().any(|c| c != '/' && c != '.')
            || token.starts_with("./")
            || token.starts_with("../");
        if !by_hand && !in_a_link && !names_something {
            return None;
        }
        // **A link's path is written as a URL**, as VS
        // Code's Markdown completion writes it: `%` as `%25` and a space as
        // `%20`, so `my file.md` does not end the link at its space. What was
        // typed is read back the same way.
        let typed = token.rsplit('/').next().unwrap_or("").chars().count();
        let token = match in_a_link {
            true => crate::markdown::percent_decoded(&token),
            false => token,
        };
        let (dir, base) = match token.rfind('/') {
            Some(i) => (&token[..=i], &token[i + 1..]),
            None => ("", token.as_str()),
        };
        // Relative to the file's own folder, as a link in it is read; a file
        // with no name yet has the working directory.
        let here = self
            .current_buffer()
            .path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.working_dir());
        let folder = match dir {
            "" => here,
            dir if dir.starts_with('~') || dir.starts_with('/') => Self::expand_tilde(dir),
            dir => here.join(dir),
        };
        // What each one is, as helix's path completion says it: a link, a
        // folder, a file.
        let mut names: Vec<(String, i64)> = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let shown = base.starts_with('.') || !name.starts_with('.');
                let folder = entry.path().is_dir();
                let kind = match entry.file_type().is_ok_and(|t| t.is_symlink()) {
                    true => crate::lsp::KIND_LINK,
                    false if folder => crate::lsp::KIND_FOLDER,
                    false => crate::lsp::KIND_FILE,
                };
                // A folder typed in full still offers its `/`: `src` offers
                // `src/`.
                (shown && name.starts_with(base) && (name != base || folder)).then(|| {
                    let slash = if folder { "/" } else { "" };
                    let name = match in_a_link {
                        true => name.replace('%', "%25").replace(' ', "%20"),
                        false => name,
                    };
                    (format!("{name}{slash}"), kind)
                })
            })
            .collect();
        names.sort();
        names.truncate(MOST);
        let items: Vec<_> = names
            .into_iter()
            .map(|(n, kind)| crate::lsp::Offer {
                kind,
                ..self.offer_over(line, typed, n)
            })
            .collect();
        (!items.is_empty()).then_some(items)
    }

    /// The words of the open buffers the word before the caret can become.
    pub(super) fn word_offers(&mut self, by_hand: bool) -> Option<Vec<crate::lsp::Offer>> {
        let n = self.word_completion;
        if n == 0 && !by_hand {
            return None;
        }
        let (line, before) = self.before_the_caret();
        let last = *before.last()?;
        // What follows the caret on the line, a few characters of it: a word
        // the caret is in the middle of is not one to be offered to itself.
        let after: Vec<char> = {
            let rope = self.current_buffer().rope();
            let head = self.sel.head().min(rope.len_chars());
            rope.chars_at(head)
                .take(LONGEST)
                .take_while(|&c| c != '\n')
                .collect()
        };
        if latin_letter(last) {
            if !by_hand && after.first().is_some_and(|&c| latin_letter(c)) {
                return None;
            }
            let typed: String = {
                let from = before
                    .iter()
                    .rposition(|&c| !latin_letter(c))
                    .map_or(0, |i| i + 1);
                before[from..].iter().collect()
            };
            let length = typed.chars().count();
            if length == 0 || (!by_hand && length < n) {
                return None;
            }
            self.read_the_open_buffers();
            // **The word the caret stands inside is not offered to itself**
            // (vim's `C-n` skips the match where it started): an offer
            // replaces only what is before the caret, so `quix` in front of
            // `end` offered `quixend` would write `quixendend`. The same word
            // written elsewhere is still offered, once fewer.
            let rest: String = after.iter().take_while(|&&c| latin_letter(c)).collect();
            let across = (!rest.is_empty()).then(|| format!("{typed}{rest}"));
            let (here, revision) = (self.current_buffer().id(), self.current_buffer().revision());
            // **Completion first, fuzzy after**. A word that starts
            // with what was typed is offered in the case typed (see
            // [`in_the_case_typed`]), so `When` and `when` are one row; then the
            // words that only hold the letters in order, as written.
            // Shown → (fuzzy?, score, how often).
            let mut found: HashMap<String, (bool, i64, u32)> = HashMap::new();
            for (&id, index) in &self.word_index {
                let read_now = id == here && index.revision == Some(revision);
                for (word, &count) in &index.latin {
                    let count = match across.as_deref() == Some(word.as_str()) && read_now {
                        true => count.saturating_sub(1),
                        false => count,
                    };
                    if count == 0 {
                        continue;
                    }
                    let (shown, fuzzy, score) = match in_the_case_typed(word, &typed) {
                        Some(shown) => (shown, false, 0),
                        None => match super::modes::in_order(word, &typed) {
                            Some(score) => (word.clone(), true, score),
                            None => continue,
                        },
                    };
                    if shown == typed {
                        continue;
                    }
                    let row = found.entry(shown).or_insert((fuzzy, score, 0));
                    // The same word in two buffers is one word, counted once
                    // per buffer; a completion beats a fuzzy reading of it.
                    if row.0 && !fuzzy {
                        *row = (false, 0, 0);
                    }
                    row.2 += count;
                }
            }
            let mut found: Vec<(String, (bool, i64, u32))> = found.into_iter().collect();
            found.sort_by(|(a, x), (b, y)| {
                x.0.cmp(&y.0)
                    .then(y.1.cmp(&x.1))
                    .then(y.2.cmp(&x.2))
                    .then(a.len().cmp(&b.len()))
                    .then(a.cmp(b))
            });
            let (started, fuzzy): (Vec<_>, Vec<_>) = found.into_iter().partition(|(_, row)| !row.0);
            let words: Vec<String> = started
                .into_iter()
                .map(|(w, _)| w)
                .chain(self.han_said_as(&typed, by_hand, &after))
                .chain(fuzzy.into_iter().map(|(w, _)| w))
                .take(MOST)
                .collect();
            let items: Vec<_> = words
                .into_iter()
                .map(|w| self.offer_over(line, length, w))
                .collect();
            return (!items.is_empty()).then_some(items);
        }
        if yumete_cjk::is_han(last) {
            // ⌈N/2⌉ 漢字 open the list by themselves, at least one; by hand
            // any number does, though a tail of one is tried only when one is
            // all there is: `沈清` that goes on nowhere is not `清`.
            let k = n.div_ceil(2).max(1);
            let run = before
                .iter()
                .rev()
                .take_while(|&&c| yumete_cjk::is_han(c))
                .count();
            let shortest = if by_hand { run.min(2) } else { k };
            if run < shortest {
                return None;
            }
            self.read_the_open_buffers();
            self.read_the_open_texts();
            // **The tail being completed is the longest one that goes on
            // somewhere**: `位于长江` finds nothing as a whole, `长江` finds
            // `长江三角洲`. At most [`LONGEST_TAIL`] (or ⌈N/2⌉ if that is
            // more), at least ⌈N/2⌉ while typing.
            let longest = LONGEST_TAIL.max(k).min(run);
            for t in (shortest..=longest).rev() {
                let typed: String = before[before.len() - t..].iter().collect();
                let mut found = self.han_words_from(&typed, &after);
                for (run, count) in self.repeated_runs(&typed, &after) {
                    let row = found.entry(run).or_default();
                    *row = (*row).max(count);
                }
                if found.is_empty() {
                    continue;
                }
                let mut found: Vec<(String, u32)> = found.into_iter().collect();
                found.sort_by(|a, b| {
                    b.1.cmp(&a.1)
                        .then(a.0.len().cmp(&b.0.len()))
                        .then(a.0.cmp(&b.0))
                });
                let items: Vec<_> = found
                    .into_iter()
                    .take(MOST)
                    .map(|(w, _)| self.offer_over(line, t, w))
                    .collect();
                return Some(items);
            }
            return None;
        }
        None
    }

    /// **The 漢字 words of the open buffers that go on from `typed`**, with
    /// how often each is written. A word whose rest already follows the
    /// caret is not offered to itself.
    fn han_words_from(&self, typed: &str, after: &[char]) -> HashMap<String, u32> {
        let t = typed.chars().count();
        let mut found: HashMap<String, u32> = HashMap::new();
        for index in self.word_index.values() {
            for (word, &count) in &index.han {
                if word.chars().count() <= t || !starts_as_typed(word, typed) {
                    continue;
                }
                let rest: Vec<char> = word.chars().skip(t).collect();
                if !after.starts_with(&rest) {
                    *found.entry(word.clone()).or_default() += count;
                }
            }
        }
        found
    }

    /// **The runs of 漢字 the open buffers repeat after `typed`**, with how
    /// often each is written: a name or a phrase of the book that no
    /// dictionary holds and the segmenter cuts, `长江三角洲`, `图书馆员`.
    ///
    /// - `typed` and up to [`RUN_REACH`] more 漢字, written at least twice;
    ///   the place being typed at is not one of them.
    /// - **Closed**: a run is dropped when the run one character longer is
    ///   written as often, since then it never stops where it would end
    ///   (`长江三角` always goes on to `洲`).
    /// - **Ends on a word**: the segmenter's last word of it is two
    ///   漢字 or more, so a run does not stop halfway into a word or on a
    ///   particle (`图书馆的`). With no dictionary every 漢字 is a word, and
    ///   nothing is offered.
    /// - **Never from one 漢字**: `typed` is two at least.
    fn repeated_runs(&self, typed: &str, after: &[char]) -> Vec<(String, u32)> {
        let t = typed.chars().count();
        if t < 2 {
            return Vec::new();
        }
        let here = self.current_buffer().id();
        let caret = {
            let rope = self.current_buffer().rope();
            rope.char_to_byte(self.sel.head().min(rope.len_chars()))
        };
        let step = typed.chars().next().map_or(1, char::len_utf8);
        let mut seen: HashMap<&str, u32> = HashMap::new();
        for (&id, (_, text)) in &self.run_texts {
            let mut from = 0;
            while let Some(at) = text[from..].find(typed).map(|i| from + i) {
                from = at + step;
                let end = at + typed.len();
                if id == here && end == caret {
                    continue;
                }
                let mut to = end;
                for c in text[end..]
                    .chars()
                    .take(RUN_REACH)
                    .take_while(|&c| yumete_cjk::is_han(c))
                {
                    to += c.len_utf8();
                    *seen.entry(&text[at..to]).or_default() += 1;
                }
            }
        }
        // A run has to be written twice, and to end on a word: `长江三角洲的`
        // ends on 的, so it is no run, and it does not hide `长江三角洲` below
        // either. The count goes first, so only those are segmented: a run
        // written once could hide no other, since a run is written as often
        // as any run that goes on from it, at least.
        seen.retain(|run, count| {
            *count >= 2
                && self
                    .segmenter
                    .segment(run)
                    .last()
                    .is_some_and(|&(a, b)| b - a >= 2)
        });
        // How often the most written longer run that goes on from it is
        // written: `中华人民` always goes on to `中华人民共和国`.
        let mut longer: HashMap<&str, u32> = HashMap::new();
        for (&run, &count) in &seen {
            for (i, _) in run.char_indices().skip(t + 1) {
                let most = longer.entry(&run[..i]).or_default();
                *most = (*most).max(count);
            }
        }
        seen.into_iter()
            .filter(|&(run, count)| longer.get(run).is_none_or(|&most| most < count))
            .filter(|&(run, _)| {
                let rest: Vec<char> = run.chars().skip(t).collect();
                !after.starts_with(&rest)
            })
            .map(|(run, count)| (run.to_string(), count))
            .collect()
    }

    /// Bring every open buffer's text up to date for [`repeated_runs`]:
    /// a buffer is read again only when its revision moved, so a key typed
    /// costs one copy of the buffer being typed in.
    fn read_the_open_texts(&mut self) {
        let open: Vec<u64> = self.buffers.iter().map(|b| b.id()).collect();
        self.run_texts.retain(|id, _| open.contains(id));
        for buffer in &self.buffers {
            let revision = buffer.revision();
            if self
                .run_texts
                .get(&buffer.id())
                .is_some_and(|(read, _)| *read == revision)
            {
                continue;
            }
            self.run_texts
                .insert(buffer.id(), (revision, buffer.rope().to_string()));
        }
    }

    /// **The 漢字 words `typed` spells in full pinyin**, most used first; only
    /// on `C-n`, and only when `typed` is all letters. A word already written
    /// after the caret is not offered again.
    fn han_said_as(&self, typed: &str, by_hand: bool, after: &[char]) -> Vec<String> {
        if !by_hand || !typed.chars().all(|c| c.is_ascii_alphabetic()) {
            return Vec::new();
        }
        let Some(said) = crate::pinyin::atoms(typed) else {
            return Vec::new();
        };
        let mut found: HashMap<&String, u32> = HashMap::new();
        for index in self.word_index.values() {
            for (word, &count) in &index.han {
                let spelled = crate::pinyin::spans_of(word, &said, true)
                    .first()
                    .is_some_and(|&(from, _)| from == 0);
                let written = after.starts_with(&word.chars().collect::<Vec<_>>());
                if spelled && !written {
                    *found.entry(word).or_default() += count;
                }
            }
        }
        let mut found: Vec<(&String, u32)> = found.into_iter().collect();
        found.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then(a.0.len().cmp(&b.0.len()))
                .then(a.0.cmp(b.0))
        });
        found.into_iter().map(|(w, _)| w.clone()).collect()
    }

    /// Bring every open buffer's words up to date. **Only the lines that
    /// changed are read again**: a buffer's lines are hashed (a novel's in a
    /// millisecond or two), and a line whose hash is new is cut once and kept,
    /// so typing into a long book costs the line being typed, not the book.
    ///
    /// **Once per stay in Insert mode**: the words typed during it are
    /// offered from the next stay on, and a key typed costs nothing here.
    fn read_the_open_buffers(&mut self) {
        if self.mode == Mode::Insert && self.words_read_in_insert {
            return;
        }
        self.words_read_in_insert = self.mode == Mode::Insert;
        let open: Vec<u64> = self.buffers.iter().map(|b| b.id()).collect();
        self.word_index.retain(|id, _| open.contains(id));
        for i in 0..self.buffers.len() {
            let (id, revision) = (self.buffers[i].id(), self.buffers[i].revision());
            if self
                .word_index
                .get(&id)
                .is_some_and(|index| index.revision == Some(revision))
            {
                continue;
            }
            let mut now: HashMap<u64, u32> = HashMap::new();
            // **A line past `:view-long-line` gives no words**, as it is not cut
            // for `w` either: copying, hashing and cutting a one-line minified
            // file of millions of characters on every key is the whole cost
            // of typing in it.
            let long = self.long_line;
            for line in self.buffers[i].rope().lines() {
                if long.is_some_and(|upto| line.len_chars() > upto) {
                    continue;
                }
                let text = line.to_string();
                let stamp = super::memo::stamp(&text);
                if !self.line_words.contains_key(&stamp) {
                    let cut = self.words_of_a_line(&text);
                    self.line_words.insert(stamp, cut);
                }
                *now.entry(stamp).or_default() += 1;
            }
            let mut index = self.word_index.remove(&id).unwrap_or_default();
            // What each line hash gained or lost since the last reading.
            let mut changes: Vec<(u64, i64)> = Vec::new();
            for (&stamp, &count) in &now {
                let was = index.lines.get(&stamp).copied().unwrap_or(0);
                if count != was {
                    changes.push((stamp, count as i64 - was as i64));
                }
            }
            for (&stamp, &was) in &index.lines {
                if !now.contains_key(&stamp) {
                    changes.push((stamp, -(was as i64)));
                }
            }
            // A line that left the cache cannot be taken back out: read the
            // buffer whole instead.
            if changes
                .iter()
                .any(|(stamp, _)| !self.line_words.contains_key(stamp))
            {
                index = WordIndex::default();
                changes = now
                    .iter()
                    .map(|(&stamp, &count)| (stamp, count as i64))
                    .collect();
            }
            for (stamp, by) in changes {
                let (latin, han) = &self.line_words[&stamp];
                for (words, into) in [(latin, &mut index.latin), (han, &mut index.han)] {
                    for word in words {
                        let count = into.entry(word.clone()).or_default();
                        *count = (*count as i64 + by).max(0) as u32;
                        if *count == 0 {
                            into.remove(word);
                        }
                    }
                }
            }
            index.lines = now;
            index.revision = Some(revision);
            self.word_index.insert(id, index);
        }
        // **The cache of cut lines is pruned, never dropped**: dropped whole
        // past 400,000 lines, it would be rebuilt and dropped again on every
        // key once the open buffers alone held that many.
        // What no open buffer has any more goes, once the cache is twice what
        // they hold; what they hold stays, so the next reading is still a diff.
        let live: usize = self
            .word_index
            .values()
            .map(|index| index.lines.len())
            .sum();
        if self.line_words.len() > 100_000 + 2 * live {
            let kept: std::collections::HashSet<u64> = self
                .word_index
                .values()
                .flat_map(|index| index.lines.keys().copied())
                .collect();
            self.line_words.retain(|stamp, _| kept.contains(stamp));
        }
    }

    /// Cut one line into its Latin words and its 漢字 words.
    fn words_of_a_line(&self, text: &str) -> LineWords {
        let chars: Vec<char> = text.chars().collect();
        let mut latin = Vec::new();
        let mut at = 0;
        while at < chars.len() {
            if !latin_letter(chars[at]) {
                at += 1;
                continue;
            }
            let from = at;
            while at < chars.len() && latin_letter(chars[at]) {
                at += 1;
            }
            let length = at - from;
            // A word, not a number.
            if (SHORTEST..=LONGEST).contains(&length)
                && chars[from..at].iter().any(|c| c.is_alphabetic())
            {
                latin.push(chars[from..at].iter().collect());
            }
        }
        let han = match chars.iter().any(|&c| yumete_cjk::is_han(c)) {
            false => Vec::new(),
            true => self
                .segmenter
                .segment(text)
                .into_iter()
                .filter(|&(a, b)| {
                    b - a >= 2
                        && b - a <= LONGEST
                        && chars[a..b].iter().all(|&c| yumete_cjk::is_han(c))
                })
                .map(|(a, b)| chars[a..b].iter().collect())
                .collect(),
        };
        (latin, han)
    }
}
