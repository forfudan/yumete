//! **同音別字** — a run no word list knows, one homophone from a word it
//! knows well (#1070).
//!
//! [`crate::names`] finds 醉翁停 because the book lists 醉翁亭. This asks the
//! same question of the language's own word list: 再接再勵 is in no table,
//! and putting 厲 (also `lì`) in place of 勵 gives a word every table has.
//! An IME slip is exactly that shape — the right sound, the wrong candidate.
//!
//! ## What is listed
//!
//! A window of 2–4 漢字 inside a run of them is listed with the words it may
//! have meant when all of these hold:
//!
//! 1. **The window is unknown.** Neither the 詞頻表 nor the 詞彙表 beside it
//!    has it, nor the book's own list. A window the tables know is a word as
//!    written, so 權利/權力 — two words — is never a finding.
//! 2. **One character, swapped for one with the same first reading, gives a
//!    common word** (`COMMON`).
//! 3. **The text around it reads much better with the swap** (`MARGIN`,
//!    `MARGIN_TWO`). 我是 and 我市 are both `wǒ shì`, and 我 + 是 is far
//!    likelier than 我市; 再接 + 再 + 勵 is far less likely than 再接再厲.
//! 4. **The suggestion is one word** (`COHESION`), not a shorter word with
//!    a neighbour attached: 似有人 is 是有人 one swap away, and 是有人 is 是 +
//!    有人.
//! 5. **The window is not inside a longer word the text has**: 石二 in
//!    一石二鳥 is 十二 one homophone away and is not a slip.
//! 6. **In a window of two, the swapped character stands alone** in the
//!    text's own best reading. A slip breaks the word it was in; a character
//!    already part of a word is not one.
//! 7. **The same spelling is not written three times or more** (`REPEATED`).
//!    A slip is a one-off; a spelling the writer keeps using is a name or a
//!    term they mean.
//!
//! Warning: **Left alone, by decision**: 的/地/得 and 在/再 (whole-sentence
//! grammar, not a word list's question; every page has dozens), characters
//! that only look alike (己/已: a slip of the hand, not of the ear), and pairs
//! where both spellings are words. There is no hand-written list of
//! always-wrong spellings: what the tables say is the whole rule.
//!
//! ## The search
//!
//! Trying every homophone of every character of every window would be some
//! hundred probes per character of the book. Instead the common words are
//! indexed once, each under every way of blanking one of its characters:
//! 再接再_ holds 再接再厲. A window then asks one key per character and gets
//! back the few common words it is one character from.

use std::cell::RefCell;
use std::collections::HashMap;

/// What the word list answers: the editor's segmenter, or a table of ten in a
/// test.
pub trait Words {
    /// Whether `word` is a word at all, counted or merely listed.
    fn knows(&self, word: &str) -> bool;
    /// `ln P(word)` from the 詞頻表; `None` when it has no count.
    fn log_prob(&self, word: &str) -> Option<f64>;
    /// Whether the 詞頻表 counts a word longer than `prefix` that starts with
    /// it. `true` is always a safe answer.
    fn extends(&self, prefix: &str) -> bool;
    /// Every counted word with `ln P ≥ at_least`, and its `ln P`.
    fn each_common(&self, at_least: f64, each: &mut dyn FnMut(&str, f64));
}

/// The editor's segmenter, asked as a word list.
pub struct Segmented<'a>(pub &'a dyn yumete_cjk::Segmenter);

impl Words for Segmented<'_> {
    fn knows(&self, word: &str) -> bool {
        self.0.knows(word)
    }
    fn log_prob(&self, word: &str) -> Option<f64> {
        self.0.log_prob(word)
    }
    fn extends(&self, prefix: &str) -> bool {
        self.0.extends(prefix)
    }
    fn each_common(&self, at_least: f64, each: &mut dyn FnMut(&str, f64)) {
        self.0.each_common(at_least, each)
    }
}

/// Characters never swapped, in the text or in a suggestion. See the module
/// header.
pub const LEFT_ALONE: [char; 5] = ['的', '地', '得', '在', '再'];

/// The longest window, in characters. Past four a Chinese word is a name or a
/// title, and a slip in it is [`crate::names`]'s.
const LONGEST: usize = 4;

/// The longest word read as one, and the longest that can hide a window
/// inside it (rule 5).
const LONGEST_WORD: usize = 8;

/// **Common**: at most this many nats rarer than 的.
///
/// The scale is relative because `ln P` depends on how big the corpus was;
/// the gap to the commonest word does not. 13 nats is about one in 440,000
/// of 的's count: four-character 成語 such as 一鼓作氣 and 甘拜下風 sit just
/// inside it, while the long tail of phrases the table counted a handful of
/// times — the ones a homophone lands on by accident — falls outside.
const COMMON: f64 = 13.0;

/// **Reads better**: the text around the window, read as a row of words, must
/// become this many nats likelier with the swap (e⁹, some 8,000 times).
///
/// A window that crosses a word boundary is the ends of two ordinary words,
/// and swapping a character there breaks both: the swapped text reads worse,
/// not better. A slip has already broken its word, leaving characters
/// stranded on their own, and mending it pays back many nats at once — a
/// four-character 成語 such as 再接再勵 twenty and more, the weakest of them
/// (一諾千斤, whose 千斤 is a word) about ten.
const MARGIN: f64 = 9.0;

/// [`MARGIN`] for a window of two, which is held higher (e¹²).
///
/// Two characters that only sound like a word are everywhere a writer chose
/// a rare character on purpose: a given name (刘坤明 is 昆明 one swap away), a
/// literary word (叱道, 赤道). Mending one pays back about as much as mending
/// a real two-character slip, so only the clearest of them are listed.
const MARGIN_TWO: f64 = 12.0;

/// **One word**: the suggestion must be this many nats likelier as a whole
/// than as its best split into shorter words (e⁷, some 1,100 times).
///
/// The 詞頻表 counts phrases too, and a phrase is a word with a neighbour
/// stuck on: 似有人 is 是有人 one swap away, and 是有人 is only 是 + 有人. A
/// 成語 is one word through and through — 再接再厲 is twenty nats likelier
/// than 再接 + 再 + 厲 — and so is a real slip's word.
const COHESION: f64 = 7.0;

/// How many characters each side of the window are read with it: enough to
/// hold the words a window may cut into.
const CONTEXT: usize = 4;

/// The cost of a character, or a listed word, the 詞頻表 never counted: rarer
/// than anything it counts.
const UNSEEN: f64 = 20.0;

/// A spelling written this many times in what is checked is meant (rule 7).
const REPEATED: usize = 3;

/// The most suggestions shown for one place.
const SHOWN: usize = 3;

/// One place a run may be a homophone slip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typo {
    /// Which line, counting from zero.
    pub line: usize,
    /// Which character of it, counting from zero.
    pub column: usize,
    /// What is written.
    pub written: String,
    /// The words it may have meant, likeliest first.
    pub wanted: Vec<String>,
}

/// The common words, each under every way of blanking one character.
///
/// Kept as two flat vectors rather than a map of strings: half a million
/// words under one and a half million keys is a few tens of megabytes this
/// way, and several times that as `String`s.
struct Index {
    /// The words, padded with `\0` past their length.
    words: Vec<[char; LONGEST]>,
    /// `(hash of the blanked word, word << 2 | blanked position)`, sorted.
    keys: Vec<(u64, u32)>,
}

/// The hash a word is filed under with position `blank` left out.
fn key(chars: &[char], blank: usize) -> u64 {
    // FNV-1a over the code points: a collision costs one comparison, since
    // every hit is checked against the window.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325 ^ chars.len() as u64;
    for (i, &c) in chars.iter().enumerate() {
        let c = if i == blank { 0 } else { c as u64 };
        hash = (hash ^ c).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl Index {
    fn new(words: &impl Words, at_least: f64) -> Index {
        let mut list: Vec<[char; LONGEST]> = Vec::new();
        let mut keys: Vec<(u64, u32)> = Vec::new();
        words.each_common(at_least, &mut |word, _| {
            let chars: Vec<char> = word.chars().collect();
            if !(2..=LONGEST).contains(&chars.len())
                || !chars.iter().all(|&c| yumete_cjk::is_han(c))
            {
                return;
            }
            let at = list.len() as u32;
            let mut padded = ['\0'; LONGEST];
            padded[..chars.len()].copy_from_slice(&chars);
            list.push(padded);
            for blank in 0..chars.len() {
                keys.push((key(&chars, blank), at << 2 | blank as u32));
            }
        });
        keys.sort_unstable();
        Index { words: list, keys }
    }

    /// The common words that differ from `window` at `blank` alone, with the
    /// character they have there.
    fn near(&self, window: &[char], blank: usize) -> impl Iterator<Item = char> + '_ {
        let hash = key(window, blank);
        let from = self.keys.partition_point(|k| k.0 < hash);
        let window: Vec<char> = window.to_vec();
        self.keys[from..]
            .iter()
            .take_while(move |k| k.0 == hash)
            .filter_map(move |&(_, v)| {
                let (at, b) = ((v >> 2) as usize, (v & 3) as usize);
                let word = &self.words[at];
                let same = b == blank
                    && word.get(window.len()).is_none_or(|&c| c == '\0')
                    && (0..window.len()).all(|i| i == blank || word[i] == window[i]);
                (same && word[blank] != window[blank]).then_some(word[blank])
            })
    }
}

/// `ch` as the text's side writes it: 厉 in a traditional text is 厲. A
/// character with no single counterpart on that side is left as it is.
fn on_side(ch: char, side: Option<crate::glyphs::Script>) -> char {
    let Some(side) = side else { return ch };
    match crate::glyphs::script(ch) {
        Some(own) if own != side => {
            let other: Vec<char> = crate::glyphs::shapes(ch)
                .chars()
                .filter(|&c| {
                    c != ch
                        && crate::glyphs::script(c) == Some(side)
                        && crate::glyphs::related(c, ch)
                })
                .collect();
            match other.as_slice() {
                [one] => *one,
                _ => ch,
            }
        }
        _ => ch,
    }
}

/// Which side a stretch of text is written on, by a show of hands: one 乾 or
/// 后 is read on both sides and must not decide it.
fn side_of(chars: impl Iterator<Item = char>) -> Option<crate::glyphs::Script> {
    use crate::glyphs::{script, Script};
    let (mut traditional, mut simplified) = (0usize, 0usize);
    for c in chars {
        match script(c) {
            Some(Script::Traditional) => traditional += 1,
            Some(Script::Simplified) => simplified += 1,
            None => {}
        }
    }
    match traditional.cmp(&simplified) {
        std::cmp::Ordering::Greater => Some(Script::Traditional),
        std::cmp::Ordering::Less => Some(Script::Simplified),
        std::cmp::Ordering::Equal => None,
    }
}

/// Everything one check needs, made once for a file or a whole book.
pub struct Typos<'a, W: Words> {
    words: &'a W,
    read: &'a dyn Fn(char) -> Option<String>,
    /// Each character's first reading, asked once.
    sounds: RefCell<HashMap<char, Option<String>>>,
    index: Index,
    /// What a character or word with no count costs a reading.
    unseen: f64,
}

/// A word one swap away from the window.
struct Near {
    /// Which character of the window was swapped, and for what.
    at: usize,
    with: char,
}

impl<'a, W: Words> Typos<'a, W> {
    /// Index the common words of `words`; `read` gives a character's first
    /// reading. `None` when the word list has no frequencies, or lists no
    /// common word of two characters or more: without 的 there is no scale
    /// to call a word common on, and with no words there is nothing to
    /// compare against.
    pub fn new(words: &'a W, read: &'a dyn Fn(char) -> Option<String>) -> Option<Typos<'a, W>> {
        let top = words.log_prob("的")?;
        let index = Index::new(words, top - COMMON);
        if index.words.is_empty() {
            return None;
        }
        Some(Typos {
            words,
            read,
            sounds: RefCell::new(HashMap::new()),
            index,
            unseen: top - UNSEEN,
        })
    }

    /// Every likely slip in `texts`, as `(which text, slip)` in reading order.
    ///
    /// `listed` is the book's own names: a window touching one is left to
    /// [`crate::names`]. Code, maths, front matter and addresses are skipped
    /// as [`crate::spell::prose_lines`] skips them. `REPEATED` counts over
    /// all of `texts`, so a name a book uses in every chapter is let through
    /// even where a chapter has it once.
    pub fn check(&self, texts: &[&str], listed: &[String]) -> Vec<(usize, Typo)> {
        let names: Vec<Vec<char>> = listed
            .iter()
            .map(|n| n.trim().chars().collect::<Vec<char>>())
            .filter(|n| n.len() >= 2)
            .collect();
        let mut out = Vec::new();
        for (which, text) in texts.iter().enumerate() {
            for typo in self.one(text, &names) {
                out.push((which, typo));
            }
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        out.retain(|(_, typo)| {
            let times = *seen.entry(typo.written.clone()).or_insert_with(|| {
                texts
                    .iter()
                    .map(|t| t.matches(typo.written.as_str()).count())
                    .sum()
            });
            times < REPEATED
        });
        out
    }

    fn one(&self, text: &str, names: &[Vec<char>]) -> Vec<Typo> {
        // The file's side, not the line's: 家 is also the 簡體 of 傢, and a
        // short line holding nothing else would vote 简体 with it.
        let whole = side_of(text.chars());
        let mut out = Vec::new();
        for (line, chars) in crate::spell::prose_lines(text) {
            let side = whole.or_else(|| side_of(chars.iter().copied()));
            let mut at = 0;
            while at < chars.len() {
                if !yumete_cjk::is_han(chars[at]) {
                    at += 1;
                    continue;
                }
                let end = (at..chars.len())
                    .find(|&j| !yumete_cjk::is_han(chars[j]))
                    .unwrap_or(chars.len());
                let run = &chars[at..end];
                for (column, len, wanted) in self.run(run, names, side) {
                    out.push(Typo {
                        line,
                        column: at + column,
                        written: run[column..column + len].iter().collect(),
                        wanted,
                    });
                }
                at = end;
            }
        }
        out
    }

    /// A character's first reading.
    fn sound(&self, ch: char) -> Option<String> {
        self.sounds
            .borrow_mut()
            .entry(ch)
            .or_insert_with(|| (self.read)(ch))
            .clone()
    }

    /// The slips in one run of 漢字: `(column, length, suggestions)`. One
    /// finding consumes its window, longest first, so a slip is listed once.
    fn run(
        &self,
        run: &[char],
        names: &[Vec<char>],
        side: Option<crate::glyphs::Script>,
    ) -> Vec<(usize, usize, Vec<String>)> {
        let named: Vec<(usize, usize)> = names
            .iter()
            .flat_map(|name| {
                (0..(run.len() + 1).saturating_sub(name.len()))
                    .filter(|&i| run[i..i + name.len()] == name[..])
                    .map(|i| (i, i + name.len()))
                    .collect::<Vec<_>>()
            })
            .collect();
        let (_, alone) = self.read(run, LONGEST_WORD);
        let mut out = Vec::new();
        let mut at = 0;
        while at + 2 <= run.len() {
            match self.at(run, &alone, at, &named, side) {
                Some((len, wanted)) => {
                    out.push((at, len, wanted));
                    at += len;
                }
                None => at += 1,
            }
        }
        out
    }

    /// The longest window starting at `at` that is a slip, and what it may
    /// have meant.
    fn at(
        &self,
        run: &[char],
        alone: &[bool],
        at: usize,
        named: &[(usize, usize)],
        side: Option<crate::glyphs::Script>,
    ) -> Option<(usize, Vec<String>)> {
        for len in (2..=LONGEST.min(run.len() - at)).rev() {
            let (from, to) = (at, at + len);
            let window = &run[from..to];
            if self.words.knows(&window.iter().collect::<String>()) {
                continue;
            }
            let mut near: Vec<Near> = Vec::new();
            for k in 0..len {
                let here = window[k];
                if LEFT_ALONE.contains(&here) || (len == 2 && !alone[from + k]) {
                    continue;
                }
                let Some(sound) = self.sound(here) else {
                    continue;
                };
                for with in self.index.near(window, k) {
                    if LEFT_ALONE.contains(&with)
                        || crate::glyphs::related(with, here)
                        || self.sound(with).as_deref() != Some(sound.as_str())
                    {
                        continue;
                    }
                    near.push(Near { at: k, with });
                }
            }
            if near.is_empty()
                || named.iter().any(|&(a, b)| a < to && from < b)
                || self.inside_a_word(run, from, to)
            {
                continue;
            }
            // The window with what is around it, read both ways.
            let margin = match len {
                2 => MARGIN_TWO,
                _ => MARGIN,
            };
            let (a, b) = (from.saturating_sub(CONTEXT), (to + CONTEXT).min(run.len()));
            let as_written = self.read(&run[a..b], LONGEST_WORD).0;
            let mut found: Vec<(f64, &Near)> = near
                .iter()
                .filter_map(|n| {
                    let mut swapped = run[a..b].to_vec();
                    swapped[from - a + n.at] = n.with;
                    let gain = self.read(&swapped, LONGEST_WORD).0 - as_written;
                    (gain >= margin && self.one_word(window, n)).then_some((gain, n))
                })
                .collect();
            if found.is_empty() {
                continue;
            }
            found.sort_by(|x, y| {
                y.0.total_cmp(&x.0)
                    .then(x.1.at.cmp(&y.1.at))
                    .then(x.1.with.cmp(&y.1.with))
            });
            // 勵 → 厉 is 勵 → 厲 written on the other side: say it on the
            // text's own, once.
            let mut wanted: Vec<String> = Vec::new();
            for (_, n) in &found {
                let mut word = window.to_vec();
                word[n.at] = on_side(n.with, side);
                let word: String = word.into_iter().collect();
                if !wanted.contains(&word) {
                    wanted.push(word);
                }
            }
            wanted.truncate(SHOWN);
            return Some((len, wanted));
        }
        None
    }

    /// Whether the window with `near`'s swap is one word rather than a
    /// shorter one with a neighbour attached ([`COHESION`]).
    fn one_word(&self, window: &[char], near: &Near) -> bool {
        let mut word = window.to_vec();
        word[near.at] = near.with;
        let whole = self.words.log_prob(&word.iter().collect::<String>());
        whole.is_some_and(|p| p - self.read(&word, word.len() - 1).0 >= COHESION)
    }

    /// Whether `run[from..to]` lies inside a longer word the table knows.
    fn inside_a_word(&self, run: &[char], from: usize, to: usize) -> bool {
        let len = to - from;
        (len + 1..=LONGEST_WORD).any(|m| {
            (to.saturating_sub(m)..=from)
                .filter(|&s| s + m <= run.len())
                .any(|s| self.words.knows(&run[s..s + m].iter().collect::<String>()))
        })
    }

    /// `ln P` of the likeliest reading of `chars` as a row of words — the
    /// maximum-probability path the segmenter walks, with no bonus for
    /// shorter words, since this compares two texts rather than cutting one —
    /// and which characters that reading leaves standing alone.
    fn read(&self, chars: &[char], longest: usize) -> (f64, Vec<bool>) {
        let n = chars.len();
        let mut best = vec![f64::NEG_INFINITY; n + 1];
        let mut back = vec![0usize; n + 1];
        best[0] = 0.0;
        for from in 0..n {
            if best[from] == f64::NEG_INFINITY {
                continue;
            }
            let mut piece = String::new();
            for to in from + 1..=n.min(from + longest) {
                piece.push(chars[to - 1]);
                let cost = match self.words.log_prob(&piece) {
                    Some(p) => Some(p),
                    None if to - from == 1 || self.words.knows(&piece) => Some(self.unseen),
                    None => None,
                };
                if let Some(cost) = cost {
                    if best[from] + cost > best[to] {
                        best[to] = best[from] + cost;
                        back[to] = from;
                    }
                }
                if !self.words.extends(&piece) {
                    break;
                }
            }
        }
        let mut alone = vec![false; n];
        let mut to = n;
        while to > 0 {
            let from = back[to];
            if to - from == 1 {
                alone[from] = true;
            }
            to = from;
        }
        (best[n], alone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word list of counts, as the 詞頻表 is one.
    struct Table(HashMap<String, f64>, f64);

    impl Table {
        fn new(rows: &[(&str, f64)]) -> Table {
            let total: f64 = rows.iter().map(|r| r.1).sum();
            Table(
                rows.iter().map(|(w, n)| (w.to_string(), *n)).collect(),
                total,
            )
        }
    }

    impl Words for Table {
        fn knows(&self, word: &str) -> bool {
            self.0.contains_key(word)
        }
        fn log_prob(&self, word: &str) -> Option<f64> {
            self.0.get(word).map(|n| (n / self.1).ln())
        }
        fn extends(&self, prefix: &str) -> bool {
            self.0
                .keys()
                .any(|w| w.len() > prefix.len() && w.starts_with(prefix))
        }
        fn each_common(&self, at_least: f64, each: &mut dyn FnMut(&str, f64)) {
            for word in self.0.keys() {
                if let Some(p) = self.log_prob(word).filter(|&p| p >= at_least) {
                    each(word, p);
                }
            }
        }
    }

    /// Ordinary prose: every character a word, a few common words, and the
    /// homophones the tests turn on.
    fn table() -> Table {
        Table::new(&[
            ("的", 4_000_000.0),
            ("在", 1_000_000.0),
            ("再", 300_000.0),
            ("地", 300_000.0),
            ("得", 300_000.0),
            ("大", 300_000.0),
            ("家", 300_000.0),
            ("大家", 100_000.0),
            ("接", 100_000.0),
            ("勵", 200.0),
            ("厲", 3_000.0),
            ("厉", 3_000.0),
            ("励", 2_000.0),
            ("再接再厲", 9_000.0),
            ("再接再厉", 9_000.0),
            ("繼", 50_000.0),
            ("續", 50_000.0),
            ("繼續", 50_000.0),
            ("努", 300.0),
            ("力", 200_000.0),
            ("努力", 60_000.0),
            ("權", 40_000.0),
            ("利", 60_000.0),
            ("權利", 30_000.0),
            ("權力", 30_000.0),
            ("快", 100_000.0),
            ("樂", 100_000.0),
            ("快樂", 50_000.0),
            ("跑", 40_000.0),
            ("我", 1_000_000.0),
            ("是", 1_500_000.0),
            ("市", 100_000.0),
            ("我市", 3_000.0),
            ("一", 1_000_000.0),
            ("石", 30_000.0),
            ("十", 200_000.0),
            ("二", 200_000.0),
            ("十二", 60_000.0),
            ("鳥", 20_000.0),
            ("一石二鳥", 5_000.0),
        ])
    }

    fn reading(c: char) -> Option<String> {
        let sound = match c {
            '勵' | '厲' | '厉' | '励' | '力' | '利' => "lì",
            '再' | '在' => "zài",
            '的' | '得' => "de",
            '地' => "dì",
            '是' | '市' | '世' => "shì",
            '石' | '十' => "shí",
            '我' => "wǒ",
            '接' => "jiē",
            '大' => "dà",
            '家' => "jiā",
            _ => return None,
        };
        Some(sound.to_string())
    }

    fn check(text: &str, words: &Table, names: &[String]) -> Vec<Typo> {
        let typos = Typos::new(words, &reading).expect("的 has a count");
        typos
            .check(&[text], names)
            .into_iter()
            .map(|(_, t)| t)
            .collect()
    }

    fn typos(text: &str) -> Vec<Typo> {
        check(text, &table(), &[])
    }

    #[test]
    fn a_homophone_in_an_idiom_is_found() {
        let found = typos("大家再接再勵，繼續努力。\n");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].written, "再接再勵");
        assert_eq!(
            found[0].wanted,
            ["再接再厲"],
            "the traditional spelling, as the line is"
        );
        assert_eq!((found[0].line, found[0].column), (0, 2));
        let simple = typos("大家再接再励，继续努力。\n");
        assert_eq!(simple.len(), 1, "{simple:?}");
        assert_eq!(
            simple[0].wanted,
            ["再接再厉"],
            "and the simplified one here"
        );
    }

    #[test]
    fn a_two_character_slip_is_found() {
        let found = typos("大家努勵。\n");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].wanted, ["努力"]);
    }

    /// 權利 and 權力 are both words: neither is a slip for the other.
    #[test]
    fn both_spellings_being_words_is_no_finding() {
        assert!(typos("權利和權力。\n").is_empty());
    }

    /// 的/地/得 and 在/再 are left alone, by decision.
    #[test]
    fn de_and_zai_are_left_alone() {
        assert!(typos("快樂的跑，快樂得跑，快樂地跑。\n").is_empty());
        assert!(
            typos("在接再厲。\n").is_empty(),
            "在 for 再 is not asked about"
        );
    }

    /// 我是 is 我 + 是, which is far likelier than 我市.
    #[test]
    fn a_window_across_two_ordinary_words_is_not_a_slip() {
        assert!(typos("我是\n").is_empty());
    }

    /// 石二 is 十二 one homophone away, inside 一石二鳥.
    #[test]
    fn a_window_inside_a_longer_word_is_not_a_slip() {
        assert!(typos("一石二鳥\n").is_empty());
    }

    #[test]
    fn code_and_front_matter_are_not_read() {
        assert!(typos("---\ntitle: 再接再勵\n---\n`再接再勵`\n```\n再接再勵\n```\n").is_empty());
    }

    #[test]
    fn a_listed_name_is_left_to_check_names() {
        assert!(check("努勵\n", &table(), &["努勵".to_string()]).is_empty());
    }

    /// Written three times, it is meant.
    #[test]
    fn a_spelling_used_again_and_again_is_meant() {
        assert_eq!(typos("努勵。努勵。\n").len(), 2);
        assert!(typos("努勵。努勵。努勵。\n").is_empty());
    }

    #[test]
    fn no_frequencies_no_findings() {
        let empty = Table(HashMap::from([("努力".to_string(), 1.0)]), 1.0);
        assert!(Typos::new(&empty, &reading).is_none());
    }
}
