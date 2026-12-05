//! **用拼音找漢字**，給搜索用。
//!
//! 模糊查詢在中文裏管到繁簡與拼音：`書齋` 搜得到「书斋」，`shuzhai` 也搜得到
//! 「书斋」「書齋」。
//!
//! ## 只認全拼
//!
//! 每一個字要吃掉**一整個音節**。`shuzhai` 找得到「書齋」，`sz` 和 `shuzh` 找不
//! 到。首字母那一路噪音太大——`sz` 在一本書裏是幾百處，而讀者要的是那一處。
//!
//! ## 為什麼這一路不能是正則
//!
//! 字形那一路（[`crate::glyphs`]）是把查詢裏的每個字換成 `[…]`，掃描仍舊交給正則
//! 引擎。**拼音不行**：查詢是拉丁字母，要配的是漢字，而「幾個漢字的讀音連起來正好
//! 是這一串字母」没有正則寫法——音節邊界要邊配邊定。所以它自己走一趟，命中與字面
//! 命中**合並**（同一條線上的兩種問法，見 `find.rs` 的 `Look`）。
//!
//! 同一個道理，它和 模糊 一樣**只在高級搜索面板裏管用**：正文的 `n`/`N` 走的是
//! `last_search` 那個正則。
//!
//! ## 熱路徑
//!
//! 每一個起點做一次深度優先，深度不超過查詢的字母數。**分支幾乎不存在**：一個字
//! 的幾個讀音互不為前綴（`長` 是 `zhang chang`），所以每一步至多一條路走得通。
//! 表用 `include_str!` 編進二進制，首次用到時解析——碼表没裝的機器上照樣能搜。

use std::collections::HashMap;
use std::sync::OnceLock;

/// 生成物，編進二進制。見 `scripts/make_readings.py`。
const TABLE: &str = include_str!("readings.txt");

/// 一串查詢最多幾個字母。**不是為了省時間，是為了關上遞歸的門**：深度就是它。
const LONGEST: usize = 64;

fn table() -> &'static HashMap<char, &'static str> {
    static ONCE: OnceLock<HashMap<char, &'static str>> = OnceLock::new();
    ONCE.get_or_init(|| {
        let mut out = HashMap::new();
        for line in TABLE.lines() {
            if line.starts_with('#') {
                continue;
            }
            let Some((head, said)) = line.split_once('\t') else {
                continue;
            };
            let Some(ch) = head.chars().next() else {
                continue;
            };
            out.insert(ch, said);
        }
        out
    })
}

/// 一個字的讀音，去調，常用的在前。不認得就是空的。
pub fn readings(ch: char) -> impl Iterator<Item = &'static str> {
    table()
        .get(&ch)
        .copied()
        .unwrap_or("")
        .split_ascii_whitespace()
}

/// 表裏出現過的每一個音節，和最長那個有多長。
///
/// 最長那個一併量出來，切分的時候不必往後試過頭（`zhuang` 是六個字母）。
fn syllables() -> &'static (std::collections::HashSet<&'static str>, usize) {
    static ONCE: OnceLock<(std::collections::HashSet<&'static str>, usize)> = OnceLock::new();
    ONCE.get_or_init(|| {
        let mut whole = std::collections::HashSet::new();
        let mut longest = 0usize;
        for said in table().values() {
            for one in said.split_ascii_whitespace() {
                whole.insert(one);
                longest = longest.max(one.len());
            }
        }
        (whole, longest)
    })
}

/// **這一串字母讀得出來嗎**。
///
/// 拼音搜索不許英文與拼音混合：一串 `[a-zA-Z]+` 不是合法的漢字拼音音節組合（可能
/// 混雜了拼音和英文），就不開拼音搜索。`renman` 是合法的音節組合，開；`daxue3` 是
/// 合法音節加數字，開；`for3hao` 含非法音節，不開；`shurufa.zhuyuhao` 的字母部分
/// 都是合法音節，開；`forfudan.com` 含 `com` 這個非法音節，不開。
///
/// **每一串都要整整齊齊切成音節，末一串也一樣。** 打了一半的那一個音節不給通融，
/// 而這一條**一個命中都不會丟**：[`say`] 只吃得下**整個**音節（`q + n > said.len()`
/// 就跳過），所以 `zhongg` 這種半截的查詢就算走完整趟慢路，也一處配不上。逐鍵
/// 搜的時候這一路於是自己開關：打到 `zhong` 纔開，`zhongg` 又關上。
///
/// 切分用的是一張「到第幾個字母為止讀得通」的表，從左往右填，所以 `xian` 這種
/// 兩種切法（`xi+an` 與 `xian`）不必回頭試。
fn sayable(letters: &[char]) -> bool {
    let (whole, longest) = syllables();
    let text: String = letters.iter().collect();
    if text.is_empty() {
        return false;
    }
    let n = text.len();
    let mut reached = vec![false; n + 1];
    reached[0] = true;
    for at in 0..n {
        if !reached[at] {
            continue;
        }
        for take in 1..=(*longest).min(n - at) {
            let Some(bit) = text.get(at..at + take) else {
                continue;
            };
            if whole.contains(bit) {
                reached[at + take] = true;
            }
        }
    }
    reached[n]
}

/// **查詢切成的一段一段**。
///
/// **字母和漢字混得起來**：`zhongguo很大`、`zhong国`、`di120`、`juan03` 都找得
/// 着，不只「整條全是字母」的那一種（`as_query` 看見一個非字母就整條回 `None`）。
/// 真實的查詢幾乎都是混的：找第一百二十章打的是 `di120`，找那一卷打的是 `juan03`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Atom {
    /// 一串 ASCII 字母。**兩種配法**：照字面，或者當成一串字的讀音。
    ///
    /// 存兩份：`said` 是小寫的（讀音表是小寫的），`typed` 是打進來的原樣——
    /// 照字面那一路在「大小寫要緊」的時候比的是後者（只存小寫的話，
    /// `--case-sensitive` 對混着寫的查詢就是**死的**）。
    Said { said: Vec<char>, typed: Vec<char> },
    /// 別的任何一個字——漢字、數字、標點。照字面配。
    Just(char),
}

/// **查詢切成 [`Atom`]**，`None` ＝ 這一條没有拼音可問。
///
/// 兩種情形回 `None`：**一個字母都没有**（那就全是字面，交給字面那一路就夠了，
/// 問讀音是白跑一趟），以及**某一串字母長過 `LONGEST`**（那是關遞歸的門）。
///
/// Warning: **大小寫在這裏收掉**，回的是小寫那一份——表裏是小寫，而讀者打 `ShuZhai`
/// 的時候心裏想的不是「這是另一個查詢」。
pub fn atoms(text: &str) -> Option<Vec<Atom>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut out: Vec<Atom> = Vec::new();
    let mut letters: Vec<char> = Vec::new();
    let close = |letters: &mut Vec<char>, out: &mut Vec<Atom>| -> bool {
        if letters.is_empty() {
            return true;
        }
        if letters.len() > LONGEST {
            return false;
        }
        let typed = std::mem::take(letters);
        let said = typed.iter().map(|c| c.to_ascii_lowercase()).collect();
        out.push(Atom::Said { said, typed });
        true
    };
    for c in text.chars() {
        match c.is_ascii_alphabetic() {
            true => letters.push(c),
            false => {
                if !close(&mut letters, &mut out) {
                    return None;
                }
                out.push(Atom::Just(c));
            }
        }
    }
    if !close(&mut letters, &mut out) {
        return None;
    }
    if !out.iter().any(|a| matches!(a, Atom::Said { .. })) {
        return None;
    }
    // **一串讀不出來，整條就不走拼音這一路**（見 [`sayable`]）。
    //
    // 這同時是這一路最大的一筆提速：不然任何一條帶字母的查詢都要在**每一個字的
    // 位置**上查一次讀音表，而 `forfudan.com` 那樣的查詢一處也配不上。量出來
    // （794 MB 的中文語料，熱緩存）：`ye -G forfudan.com` **10.44 秒 → 0.9 秒**。
    let ok = out.iter().all(|atom| match atom {
        Atom::Said { said, .. } => sayable(said),
        Atom::Just(_) => true,
    });
    ok.then_some(out)
}

/// **查詢能不能當拼音用**：非空、不太長、全是 ASCII 字母。
///
/// Warning: 只剩測試在用。活的那兩處（高級搜索面板、挑選器）走的是 [`atoms`]。
#[cfg(test)]
fn as_query(text: &str) -> Option<Vec<char>> {
    let text = text.trim();
    let ok =
        !text.is_empty() && text.len() <= LONGEST && text.chars().all(|c| c.is_ascii_alphabetic());
    ok.then(|| text.to_ascii_lowercase().chars().collect())
}

/// **這一條查詢配得上的那些段**，按**字**計，互不重疊。
///
/// 和正則的 `find_iter` 一個規矩：從左往右，配上了就從它的末尾接着找。
///
/// `fold` 說簡繁異體算不算同一個字——面板那一扇有一個開關管它，挑選器一律算。
pub fn spans_of(text: &str, atoms: &[Atom], fold: bool) -> Vec<(usize, usize)> {
    spans_cased(text, atoms, fold, true)
}

/// 同上，但說得出大小寫要不要緊——`fold_case` 為假時照字面那一路分大小寫。
pub fn spans_cased(text: &str, atoms: &[Atom], fold: bool, fold_case: bool) -> Vec<(usize, usize)> {
    if atoms.is_empty() {
        return Vec::new();
    }
    // **一整條都是字母的查詢，整行都是 ASCII 就不必問**（量出來的）。
    //
    // 這一檔裏 `eat` 的 `literal_ok` 是假的（`atoms.len() > 1` 不成立），於是每一段
    // 都只能走 `say`——而 `say` 查的是讀音表，**表裏一個 ASCII 字符都没有**
    // （`no_ascii_character_has_a_reading` 把整張表掃過）。所以整行都是 ASCII 的
    // 時候，這一趟**不可能**配上任何東西，不必 `chars().collect()` 一個 Vec、再從
    // 每一個位置試一遍。`is_ascii` 是按字節掃的，還會向量化。
    //
    // Warning: **判準只能是 ASCII，不能是「有没有漢字」。** 讀音表裏有假名、注音
    // 符號、康熙部首——搜 `ka` 配得上「か」，而「有没有漢字」那道閘會把只有假名的
    // 行整行跳掉，真會丟命中（`a_reading_does_not_mean_a_han_character` 守着）。
    //
    // Warning: **混着寫的那一檔套不上這條。** `zhong-guo` 的 `zhong` 是許照字面配
    // ASCII 的（`literal_ok` 為真），稿子裏真有 `zhong-guo` 這七個字母就該中。
    //
    // 量出來的（本倉帶 `target/`，`-uu`，熱緩存）：`ye --grep zhuyuhao` 12.74 秒 →
    // 2.46 秒，和同一棵樹上的漢字查詢（2.27 秒）差 8%；散文那一邊不受影響。
    if atoms.len() == 1 && text.is_ascii() {
        return Vec::new();
    }
    let hay: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    // **先問篩子，再走深度優先**。頭一段配不上這個字，`eat` 一定
    // 回 `None`——而問篩子是一次位測試，問 `eat` 是一次讀音表查找。量出來
    // （794 MB 的中文語料）：`ye -G zhongguo` 12.9 秒 → 1.6 秒。
    sifted(atoms, fold, fold_case, |sieve| {
        let mut at = 0usize;
        while at < hay.len() {
            if !sieve.may(hay[at]) {
                at += 1;
                continue;
            }
            match eat(&hay, at, atoms, 0, fold, fold_case) {
                // 配上了零個字（查詢是空的）不算一段，否則這個迴圈不往前走。
                Some(end) if end > at => {
                    out.push((at, end));
                    at = end;
                }
                _ => at += 1,
            }
        }
    });
    out
}

/// **哪些字可能起頭**——走查的篩子。
///
/// 一張 BMP 的位圖（1024 個 `u64`，8 KB）加一個收容基本多文種平面以外那幾個字的
/// 集合。問一次是兩次取數加一次位移，比每一個位置問讀音表那張 HashMap 省。
struct Starts {
    bits: Vec<u64>,
    far: std::collections::HashSet<char>,
}

impl Starts {
    fn new() -> Starts {
        Starts {
            bits: vec![0; 1024],
            far: std::collections::HashSet::new(),
        }
    }

    fn add(&mut self, ch: char) {
        let n = ch as u32;
        match n < 0x1_0000 {
            true => self.bits[(n >> 6) as usize] |= 1u64 << (n & 63),
            false => {
                self.far.insert(ch);
            }
        }
    }

    fn may(&self, ch: char) -> bool {
        let n = ch as u32;
        match n < 0x1_0000 {
            true => self.bits[(n >> 6) as usize] & (1u64 << (n & 63)) != 0,
            false => self.far.contains(&ch),
        }
    }
}

/// 頭一段配得上的那些字——**只看第一個字**，所以它是個真超集：篩子說不中的位置，
/// [`eat`] 一定也回 `None`。
///
/// 三條路要收齊，與 [`eat`] 的頭一步逐條對着寫：
///
/// - `Just(c)`：那個字本身，`fold` 開着再加它的異體。
/// - `Said` 照字面（只有混着寫纔許，`atoms.len() > 1`）：那一串的頭一個字母。
/// - `Said` 問讀音：讀音表裏**某個讀音正好是這一串的開頭**的那些字。
fn starts_of(atoms: &[Atom], fold: bool, fold_case: bool) -> Starts {
    let mut out = Starts::new();
    match &atoms[0] {
        Atom::Just(c) => {
            out.add(*c);
            if fold {
                for one in crate::glyphs::shapes(*c).chars() {
                    out.add(one);
                }
            }
        }
        Atom::Said { said, typed } => {
            if atoms.len() > 1 {
                match fold_case {
                    // 折大小寫的時候兩種拼法都進得來。
                    true => {
                        if let Some(c) = said.first() {
                            out.add(*c);
                            out.add(c.to_ascii_uppercase());
                        }
                    }
                    false => {
                        if let Some(c) = typed.first() {
                            out.add(*c);
                        }
                    }
                }
            }
            for (ch, reads) in table() {
                let fits = reads.split_ascii_whitespace().any(|one| {
                    one.len() <= said.len() && one.bytes().zip(said).all(|(x, &y)| x as char == y)
                });
                if fits {
                    out.add(*ch);
                }
            }
        }
    }
    out
}

/// 建好的那一張，按查詢存着——**一趟搜索建一次**，不是一行建一次。
///
/// Warning: 鑰匙要帶上 `fold` 和 `fold_case`：`Just` 那一支的異體看前者，照字面那一支
/// 的大小寫看後者。少一格就會把上一趟的篩子用在這一趟上。
fn sifted<T>(atoms: &[Atom], fold: bool, fold_case: bool, with: impl FnOnce(&Starts) -> T) -> T {
    /// 存着的那一份：鑰匙（查詢、折異體、折大小寫）加篩子本身。
    type Held = Option<(Vec<Atom>, bool, bool, Starts)>;
    thread_local! {
        static HELD: std::cell::RefCell<Held> = const { std::cell::RefCell::new(None) };
    }
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let same = held
            .as_ref()
            .is_some_and(|(a, f, c, _)| a == atoms && *f == fold && *c == fold_case);
        if !same {
            *held = Some((
                atoms.to_vec(),
                fold,
                fold_case,
                starts_of(atoms, fold, fold_case),
            ));
        }
        with(&held.as_ref().expect("just put one there").3)
    })
}

/// 同一個字嗎——`fold` 開着的時候簡繁異體算同一個。
fn same(want: char, have: char, fold: bool) -> bool {
    want == have || (fold && crate::glyphs::shapes(want).contains(have))
}

/// 從第 `i` 個字、第 `a` 段起，能不能把查詢吃完；能就回末尾那一個字的後面一格。
fn eat(
    hay: &[char],
    i: usize,
    atoms: &[Atom],
    a: usize,
    fold: bool,
    fold_case: bool,
) -> Option<usize> {
    let Some(atom) = atoms.get(a) else {
        return Some(i);
    };
    match atom {
        Atom::Just(c) => match same(*c, *hay.get(i)?, fold) {
            true => eat(hay, i + 1, atoms, a + 1, fold, fold_case),
            false => None,
        },
        Atom::Said { said, typed } => {
            // **只有混着寫的查詢纔許照字面配。**
            //
            // 一整條都是字母的時候（`shuzhai`），這一路要的就是「念作這幾個字母
            // 的那幾個漢字」——字面那一路本來就在跑，它會配上稿子裏真的那七個
            // 字母。兩路分工，所以 `spans("shuzhai", …)` 必須是空的，那是一條舊
            // 不變式（`letters_in_the_prose_are_not_read_as_readings`）。
            //
            // 混着寫就不一樣了：`zhong-guo` 裏那個 `zhong` 既可以是「中」的讀音，
            // 也可以就是稿子裏真的那五個字母。
            //
            // Warning: **`ch第3` 那種走不到這裏**：`ch` 不成音節，
            // 整條查詢根本不問讀音了（[`sayable`]）。這一路留給的是**每一串都讀
            // 得出來**而稿子裏偏偏寫着那幾個字母的那一種。
            let literal_ok = atoms.len() > 1;
            // **大小寫要緊的時候比打進來的那一份。** 一律比小寫的話，
            // `--case-sensitive` 對混着寫的查詢是死的（`Alpha中` 會中 `alpha中`）。
            let want: &[char] = match fold_case {
                true => said,
                false => typed,
            };
            let fits = literal_ok
                && hay.len() >= i + want.len()
                && hay[i..i + want.len()]
                    .iter()
                    .zip(want)
                    .all(|(h, s)| match fold_case {
                        true => h.to_ascii_lowercase() == *s,
                        false => h == s,
                    });
            if fits {
                if let Some(end) = eat(hay, i + want.len(), atoms, a + 1, fold, fold_case) {
                    return Some(end);
                }
            }
            say(hay, i, said, 0, atoms, a, fold, fold_case)
        }
    }
}

/// 一串字母當讀音吃：從第 `i` 個字、第 `q` 個字母起。
///
/// Warning: **讀音按表裏的次序試，先到先得**：表裏常用的在前，所以歧義處取的是常用那
/// 一讀。找的是「有没有」，不是「哪一種最好」——搜索交出一段就夠了。
#[allow(clippy::too_many_arguments)]
fn say(
    hay: &[char],
    i: usize,
    said: &[char],
    q: usize,
    atoms: &[Atom],
    a: usize,
    fold: bool,
    fold_case: bool,
) -> Option<usize> {
    if q == said.len() {
        return eat(hay, i, atoms, a + 1, fold, fold_case);
    }
    let ch = *hay.get(i)?;
    for syllable in readings(ch) {
        let n = syllable.len();
        if q + n > said.len() {
            continue;
        }
        if !syllable
            .bytes()
            .zip(&said[q..q + n])
            .all(|(x, &y)| x as char == y)
        {
            continue;
        }
        if let Some(end) = say(hay, i + 1, said, q + n, atoms, a, fold, fold_case) {
            return Some(end);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 那幾條測試寫的是「整條全是字母」那一種——那一種照樣要對。
    fn spans(text: &str, said: &[char]) -> Vec<(usize, usize)> {
        let atoms = vec![Atom::Said {
            said: said.to_vec(),
            typed: said.to_vec(),
        }];
        spans_of(text, &atoms, true)
    }

    /// **字母和漢字混得起來**。
    ///
    /// 查詢不必整條是拼音或整條是字面：`zhongguo很大`、`zhong国`、`di120`、
    /// `juan03` 都找得着。真實的查詢幾乎都是混的——找第一百二十章打的是 `di120`。
    #[test]
    fn letters_and_漢字_mix_in_one_query() {
        let look =
            |text: &str, query: &str| spans_of(text, &atoms(query).unwrap_or_default(), true);

        // 讀音在前、漢字在後。
        assert_eq!(look("中國很大。", "zhongguo很大"), [(0, 4)]);
        assert_eq!(look("中國很大。", "zhong国"), [(0, 2)], "簡繁照折");
        // 漢字在前、讀音在後。
        assert_eq!(look("中國很大。", "中guo"), [(0, 2)]);
        // 讀音加數字——真實的檔名就長這樣。
        assert_eq!(look("卷03/第120章.md", "juan03"), [(0, 3)]);
        assert_eq!(look("卷03/第120章.md", "di120"), [(4, 8)]);
        assert_eq!(look("卷03/第120章.md", "juan03/di120"), [(0, 8)]);

        // **一個字母都没有就不勞駕這一路**：那是字面那一路的事。
        assert!(atoms("很大").is_none());
        assert!(atoms("").is_none());

        // **有一串讀不出來，整條就不問讀音了**（判詞在 [`sayable`]）。
        // `md` 不成音節，所以 `di120章.md` 這一條整條走字面——`di` 那一半換不
        // 到「第」。這是那一條規矩明碼標價的代價，有意如此。
        assert!(look("卷03/第120章.md", "di120章.md").is_empty());
        // **整條都是字母的那一種只問讀音**，字面歸字面那一路——見
        // `letters_in_the_prose_are_not_read_as_readings`。
        assert!(look("卷03/第120章.md", "md").is_empty());
    }

    /// **那道閘的前提：讀音表裏一個 ASCII 字符都没有。**
    ///
    /// `spans_cased` 的快路是「整行都是 ASCII 就不必問」。表裏要是混進一個 ASCII
    /// 的鍵，那道閘就會**悄悄漏掉一處命中**——整張表掃一遍，比推理可靠。
    #[test]
    fn no_ascii_character_has_a_reading() {
        let ascii: Vec<char> = table().keys().copied().filter(char::is_ascii).collect();
        assert!(ascii.is_empty(), "ASCII 竟然有讀音：{ascii:?}");
        assert!(
            table().len() > 10_000,
            "表要是空的，上面那一句什麼都没驗：{}",
            table().len()
        );
    }

    /// **判準不許換成「有没有漢字」。**
    ///
    /// 讀音表裏有假名、注音符號、康熙部首——搜 `ka` 配得上「か」，可「か」不是
    /// 漢字（`is_han` 的註釋寫得明白：假名與標點有意不收）。那道閘會把只有假名的
    /// 行整行跳掉。
    #[test]
    fn a_reading_does_not_mean_a_han_character() {
        assert!(readings('か').any(|s| s == "ka"), "假名有讀音");
        assert!(!yumete_cjk::word::is_han('か'), "可它不是漢字");
        let one = atoms("ka").unwrap();
        assert_eq!(one.len(), 1, "整條都是字母");
        assert_eq!(
            spans_of("這一行有個 か 字", &one, true),
            [(6, 7)],
            "一樣要找得到"
        );
    }

    /// **整行都是 ASCII 的時候，整條都是字母的查詢直接跳過**。
    ///
    /// 這是一道提速的閘（`ye --grep zhuyuhao -uu` 在帶 `target/` 的倉上 12.74 秒 →
    /// 2.46 秒），所以這裏驗的是**它没有順手扔掉任何東西**：混着寫的那一檔照字面
    /// 配 ASCII 的本事要一點不少。
    #[test]
    fn an_ascii_line_still_answers_a_mixed_query() {
        // ① 整條都是字母：全是 ASCII 的行本來就配不上（那是字面那一路的事），閘前
        //    閘後都是空的——見 `letters_in_the_prose_are_not_read_as_readings`。
        let one = atoms("shuzhai").unwrap();
        assert_eq!(one.len(), 1, "整條都是字母就是一段");
        assert!(spans_of("shuzhai in the prose", &one, true).is_empty());
        assert!(spans_of("nothing here at all", &one, true).is_empty());
        // 有漢字就照舊中。
        assert_eq!(spans_of("在書齋裏", &one, true), [(1, 3)]);

        // ② **混着寫的那一檔不許套那道閘**：`zhong` 這一段許照字面配 ASCII，
        //    而整行一個漢字都没有。
        let mixed = atoms("zhong-guo").unwrap();
        assert!(mixed.len() > 1, "混着寫纔有不止一段");
        assert_eq!(
            spans_of("see zhong-guo here", &mixed, true),
            [(4, 13)],
            "整行都是 ASCII，可這一條照字面就該中"
        );
        // 同一條查詢，漢字那一路也還在。
        assert_eq!(spans_of("中-國", &mixed, true), [(0, 3)]);
    }

    /// 簡繁那一折跟着開關走——關掉就不折。
    #[test]
    fn the_variants_switch_reaches_the_pinyin_pass_too() {
        let atoms = atoms("zhong国").unwrap();
        assert_eq!(spans_of("中國很大。", &atoms, true), [(0, 2)], "折：國算国");
        assert!(
            spans_of("中國很大。", &atoms, false).is_empty(),
            "不折：不算"
        );
        assert_eq!(
            spans_of("中国很大。", &atoms, false),
            [(0, 2)],
            "本來就是它，不必折"
        );
    }

    #[test]
    fn a_character_says_what_it_says() {
        assert_eq!(readings('天').collect::<Vec<_>>(), ["tian"]);
        // 多音字全收，不按頻次砍。
        assert!(readings('長').any(|s| s == "zhang"));
        assert!(readings('長').any(|s| s == "chang"));
        // ü 兩種寫法都在。
        assert!(readings('女').any(|s| s == "nv"));
        assert!(readings('女').any(|s| s == "nu"));
        // 不是漢字的，安靜地没有讀音。
        assert_eq!(readings('a').count(), 0);
    }

    #[test]
    fn a_whole_syllable_each_and_nothing_less() {
        let text = "那年書齋下起了大雪";
        assert_eq!(spans(text, &as_query("shuzhai").unwrap()), [(2, 4)]);
        // 只認全拼：首字母和半個音節都不算。
        assert!(spans(text, &as_query("sz").unwrap()).is_empty());
        assert!(spans(text, &as_query("shuzh").unwrap()).is_empty());
    }

    #[test]
    fn simplified_and_traditional_both_answer_to_the_same_letters() {
        // 拼音這一路自己就跨簡繁——兩邊念的是同一個音。
        assert_eq!(spans("书斋", &as_query("shuzhai").unwrap()), [(0, 2)]);
        assert_eq!(spans("書齋", &as_query("shuzhai").unwrap()), [(0, 2)]);
    }

    #[test]
    fn a_second_reading_is_tried_when_the_first_does_not_fit() {
        // 長 的頭一讀是 zhang，而 changjiang 要的是第二讀。
        assert_eq!(spans("長江", &as_query("changjiang").unwrap()), [(0, 2)]);
        assert_eq!(spans("長大", &as_query("zhangda").unwrap()), [(0, 2)]);
    }

    #[test]
    fn found_twice_is_listed_twice_and_they_do_not_overlap() {
        let text = "書齋，書齋";
        assert_eq!(spans(text, &as_query("shuzhai").unwrap()), [(0, 2), (3, 5)]);
    }

    #[test]
    fn letters_in_the_prose_are_not_read_as_readings() {
        // 「shuzhai」這七個字母自己不是漢字，拼音這一路配不上它——字面那一路會。
        assert!(spans("shuzhai", &as_query("shuzhai").unwrap()).is_empty());
    }

    #[test]
    fn a_query_that_is_not_letters_is_not_a_pinyin_query() {
        assert!(as_query("").is_none());
        assert!(as_query("  ").is_none());
        assert!(as_query("書齋").is_none());
        assert!(as_query("shu zhai").is_none());
        assert!(as_query(&"a".repeat(LONGEST + 1)).is_none());
        assert_eq!(
            as_query(" ShuZhai ").unwrap().iter().collect::<String>(),
            "shuzhai"
        );
    }
}

#[cfg(test)]
mod can_it_be_read {
    use super::*;

    /// **讀不出來的那一串，整條查詢就不走拼音**。
    ///
    /// 例子同 [`sayable`]：`renman`、`daxue3`、`shurufa.zhuyuhao` 開拼音搜索，
    /// `for3hao`、`forfudan.com` 不開。
    #[test]
    fn a_query_that_cannot_be_read_does_not_ask_the_readings() {
        for yes in [
            "renman",
            "daxue3",
            "shurufa.zhuyuhao",
            "zhongguo",
            "di120",
            "juan03",
        ] {
            assert!(atoms(yes).is_some(), "讀得出來：{yes}");
        }
        for no in ["for3hao", "forfudan.com", "xyzzyqq", "github.com", "readme"] {
            assert!(atoms(no).is_none(), "讀不出來，不該走拼音：{no}");
        }
    }

    /// **半截的音節這一路自己關掉，而且一個命中都不會丟。**
    ///
    /// [`say`] 只吃得下整個音節，所以 `zhongg` 就算走完整趟慢路，也一處配不上。
    /// 逐鍵搜的時候這一路於是自己開關：打到 `zhong` 纔開，`zhongg` 又關上，而
    /// 關着的那幾鍵本來就没有拼音命中可給。
    #[test]
    fn half_a_syllable_turns_the_path_off_and_loses_nothing() {
        let said = |q: &str| {
            atoms(q)
                .map(|a| spans_of("中國人", &a, true))
                .unwrap_or_default()
        };
        assert!(!said("zhong").is_empty(), "整個音節配得上");
        assert!(atoms("zhongg").is_none(), "半截的不走這一路");
        // 而它本來就配不上任何東西——不是這一條把命中弄丟了。
        for half in ["zhongg", "zhonggu"] {
            let anyway = Atom::Said {
                said: half.chars().collect(),
                typed: half.chars().collect(),
            };
            assert!(
                spans_of("中國人", &[anyway], true).is_empty(),
                "{half} 強行走一趟也配不上：這一路只吃整個音節"
            );
        }
    }

    /// 一個字母都没有的查詢本來就不問讀音——那是字面那一路的事。
    #[test]
    fn a_query_with_no_letters_never_asked_in_the_first_place() {
        assert!(atoms("中國").is_none());
        assert!(atoms("。。。").is_none());
        assert!(atoms("").is_none());
    }
}
