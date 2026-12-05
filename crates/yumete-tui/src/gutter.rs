use super::*;

/// How much air stands between a line number and the writing.
///
/// **Two cells, and the second one is spoken for** (#484). It is where the
/// 改動條 goes — the column that says which lines differ from the disk, or from
/// git (#298, #55) — so the space is being left now rather than taken from the
/// writing later: a page whose measure shifts by a cell the day a feature
/// lands is a page that reflows under the reader.
///
/// Until then it is air, and air is no loss: one cell beside a 漢字 is half a
/// character's margin, and the numbers crowded the text.
pub(crate) const GUTTER_AIR: usize = 2;

/// 語言服務器那一欄：記號一格，再一格空氣（#53/#54）。
///
/// **次序照 helix**（`GutterConfig::default`，25.07.1 的出廠值是
/// `[Diagnostics, Spacer, LineNumbers, Spacer, Diff]`）——診斷在**最左**，號碼在
/// 它右邊。
///
/// Warning: **只有代碼檔纔有這一欄。** 小説不會有語言服務器，而這兩格是從正文身上要
/// 的——中文裏兩格是一個整字。判準是這個緩衝區的語法是不是 `Code`，不是「服務
/// 器起來了沒有」：後者會讓版心隨一個子進程的生死伸縮。
pub(crate) const PROBLEM_GUTTER: usize = 2;

/// How lines are numbered: what `:line-numbers` chose this session, else
/// the config.
pub(crate) fn numbers(editor: &Editor, config: &Config) -> LineNumbers {
    use yumete_core::editor::LineNumbers as Mode;
    if editor.zen() {
        return LineNumbers::None;
    }
    match editor.line_numbers_chosen() {
        Some(Mode::Absolute) => LineNumbers::Absolute,
        Some(Mode::Relative) => LineNumbers::Relative,
        Some(Mode::None) => LineNumbers::None,
        None => config.editor.line_numbers,
    }
}

/// The gutter, or nothing when the frame cannot afford it **and** two cells of
/// writing.
///
/// Warning: **A 漢字 needs two cells, and one cell draws nothing at all.** At a frame
/// width of 4 a 3-cell gutter would leave 1, and ratatui cannot put a two-cell
/// glyph in one cell — so 春夏秋冬 would come out as four blank rows with the
/// manuscript untouched underneath, while Latin stays readable and hides it.
///
/// Helix 25.07.1, measured in a pty at every width from 4 to 12: it drops its
/// gutter below 8 columns and gives the writing the whole frame (at 4 it draws
/// 春夏), and from 8 it draws the gutter — where **its** text column is 1 cell
/// and 春夏秋冬天氣好 draws blank, which is this same bug one window wider.
/// So the rule here is the one it is reaching for rather than the width it
/// reaches for it at: the writing never gets fewer than two cells.
pub(crate) fn gutter_in(width: usize, total_lines: usize, mode: LineNumbers, code: bool) -> usize {
    let want = gutter_width(total_lines, mode, code);
    match width >= want + 2 {
        true => want,
        false => 0,
    }
}

/// The width of the line-number gutter for a given mode (digits + the air),
/// plus the diagnostics column when this buffer is code.
pub(crate) fn gutter_width(total_lines: usize, mode: LineNumbers, code: bool) -> usize {
    match mode {
        LineNumbers::None => 0,
        _ => {
            total_lines.max(1).to_string().len()
                + GUTTER_AIR
                + match code {
                    true => PROBLEM_GUTTER,
                    false => 0,
                }
        }
    }
}

/// 檔末那個換行符後面的那一格，若有。
///
/// `foo\n` 在 ropey 裏是兩行，而寫稿的人只寫了一行：第二格是上一行的**結束符**
/// 畫出來的，不是檔裏的一行。所以它不報行號——報了，末尾的換行符就看成「多出來
/// 一行」。helix 的答案是行還在、光標進得去，但號碼欄畫 `~`，這裏跟它一樣。
///
/// 空檔沒有這一格：它只有一行，而那一行不是誰的結束符畫出來的。
pub(crate) fn tail_row(rope: &yumete_core::Rope) -> Option<usize> {
    let last = rope.len_lines().checked_sub(1)?;
    (last > 0 && rope.line(last).len_chars() == 0).then_some(last)
}

/// The gutter text for line `i` (0-based) given the cursor line and mode.
/// `tail` marks [`tail_row`], which gets `~` in place of a number.
pub(crate) fn gutter_text(
    i: usize,
    cursor_line: usize,
    width: usize,
    mode: LineNumbers,
    tail: bool,
) -> String {
    if tail && mode != LineNumbers::None {
        return format!(
            "{:>w$}{}",
            "~",
            " ".repeat(GUTTER_AIR),
            w = width - GUTTER_AIR
        );
    }
    match mode {
        LineNumbers::None => String::new(),
        LineNumbers::Absolute => {
            format!(
                "{:>w$}{}",
                i + 1,
                " ".repeat(GUTTER_AIR),
                w = width - GUTTER_AIR
            )
        }
        LineNumbers::Relative => {
            let air = " ".repeat(GUTTER_AIR);
            let w = width - GUTTER_AIR;
            if i == cursor_line {
                // Show the absolute number on the cursor line, left-aligned.
                format!("{:<w$}{air}", i + 1)
            } else {
                format!("{:>w$}{air}", i.abs_diff(cursor_line))
            }
        }
    }
}

/// 剪口的上緣：`▔`（U+2594，八分之一上塊）。
///
/// **刪掉的行沒有自己的一行可以塗**——它是兩行之間的一道縫。所以這一種不鋪滿
/// 一格，只在缺口下面那一行的頭上畫一條細線：位置說的是「剪口在這兒」，鋪滿
/// 一格說的會是「這一行沒了」，而那一行好端端地在那裏。helix 也是把它記在下面
/// 那一行（`hunk.after.start`，純刪的 after 是個空區間），這裏跟它一樣。
///
/// Warning: **順帶一個好處：形狀也分得開。** 另外兩種是鋪滿的一格，這一種是一條邊。
/// 百個男人裏有八個分不出紅綠，而「綠/藍/朱」這一組只有靠形狀纔不必單靠顏色
/// 說話——`theme.rs` 的 `word_hue` 為同一件事寫過同一條理由。
const CUT_ABOVE: &str = "▔";

/// 剪口在檔尾：下面沒有行了，線畫在最後一行的腳下（`▁`，U+2581）。
const CUT_BELOW: &str = "▁";

/// 改動條本身的字形：`▍`（U+258D，左五八分塊）。
///
/// **畫一個字，不塗滿一格**（同 helix：更細，而且和正文中間還有一些距離）。helix
/// 畫的就是這個字（`helix-view/src/gutter.rs` 的 `diff`），用前景色——字形只佔格子的
/// 八分之五又靠左，所以右邊自己留出一條縫，離正文遠一點。塗滿底色又粗又貼着字。
///
/// Warning: 和剪口同一個毛病：整個方塊區是 East Asian Ambiguous，CJK 字體下佔兩格。
/// 量出兩格就退回塗滿底色——那一版寬窄是對的，只是粗。
pub(crate) const CHANGE_BAR: &str = "▍";

/// 剪口畫成哪個字符。
///
/// Warning: **U+2580–U+259F 整個方塊區都是 East Asian Ambiguous**，在 CJK 字體的終端
/// 上一個方塊佔**兩格**——而這一格只有一格寬，多出來的那一格會把整行往右推。所以
/// 量一量再畫，量出兩格就退回 ASCII：`-` 正是 git 自己給刪掉那一行的記號，`_` 是
/// 它落在腳下的樣子，兩個都是一格，任何字體都一樣。
///
/// `narrow` 由呼叫方量（`yumete_cjk::char_width`，答案是啓動時問終端問來的），
/// 分開是為了這一支能單獨測——那個寬度是個行程全局，測試裏翻它會弄紅鄰居。
pub(crate) fn cut_glyph(above: bool, narrow: bool) -> &'static str {
    match (above, narrow) {
        (true, true) => CUT_ABOVE,
        (false, true) => CUT_BELOW,
        (true, false) => "-",
        (false, false) => "_",
    }
}

/// 這一列的改動條要不要畫，畫哪一種。
///
/// 剪口**只畫在段首那一列**：它說的是「這一段和上一段之間剪掉了東西」，而折行
/// 折出來的每一列並不是一段的開頭。新添與改過反過來，**整段每一列都畫**——那纔
/// 成其為一「條」，也纔是「改動條」這個名字的意思。
pub(crate) fn diff_mark(editor: &Editor, row: &wrap::Row) -> Option<yumete_core::vcs::Change> {
    let change = editor.vcs_mark(row.line)?;
    (row.starts_line() || !change.is_cut()).then_some(change)
}

/// 改動條那一格：新添與改過是**底色**，剪口是一條邊。
///
/// `band` 是這一格本來的底（頁面，或者 `:view-numbers-fill` 的那一條）——剪口
/// 借它，因為那一條線是畫**在**紙上的，不是一塊自己的地。
pub(crate) fn diff_cell(
    change: yumete_core::vcs::Change,
    ink: crate::theme::Palette,
    band: Style,
) -> Span<'static> {
    use crate::theme::Accent;
    use yumete_core::vcs::Change;
    // `▍` 一格畫得下纔畫它；畫不下就退回塗滿（見 `CHANGE_BAR`）。
    let bar = |accent: Accent| -> Span<'static> {
        let colour = ink.vcs(accent);
        match yumete_cjk::char_width(CHANGE_BAR.chars().next().unwrap_or(' ')) == 1 {
            true => Span::styled(CHANGE_BAR, band.fg(colour)),
            false => Span::styled(" ", Style::default().bg(colour)),
        }
    };
    match change {
        // 綠＝新添、藍＝改過，和 `:diff` 那張單子、和 git 自己一個意思。
        Change::Added => bar(Accent::Green),
        Change::Changed => bar(Accent::Azure),
        Change::CutAbove | Change::CutBelow => {
            let narrow = yumete_cjk::char_width(CUT_ABOVE.chars().next().unwrap_or(' ')) == 1
                && yumete_cjk::char_width(CUT_BELOW.chars().next().unwrap_or(' ')) == 1;
            let glyph = cut_glyph(change == Change::CutAbove, narrow);
            Span::styled(glyph, band.fg(ink.mark()))
        }
    }
}

/// 語言服務器那一格：**朱是一塊鋪滿的顏色，另外三檔是淡底加一個字**。
///
/// 符號可以不要，只要鋪滿；別的顏色不要太突出，紅色可以突出——而淡底太淡的三檔
/// 光靠底色認不出，所以它們帶符號。
///
/// 落下來的形狀正好各司其職：
///
/// - **錯**是一塊原色的朱，**不寫字**——它要的是一眼看見，而一塊滿的顏色比任何
///   字都響。朱在這本書裏只說一句話：「這裏不對」。
/// - **警告/說明/建議**是很淡的底（1.5:1）加一個字（`!`/`i`/`·`）。底太淡，
///   光靠它認不出是哪一檔，字把這件事補上；而字又讓它們**不必**畫響——安靜正是
///   這三檔要的。
///
/// Warning: **響度分兩級，而那是不靠顏色的那條線索。** 百個男人裏有八個分不出紅綠
/// （`theme.rs` 的 `word_hue` 和剪口那一格爲同一件事寫過同一條理由）。分不出
/// 色相的人照樣分得出「一塊滿的亮顏色」和「一個字」，也就照樣看得見哪一行是錯。
/// 所以「朱最響、另外三檔都不許升上來」是**要求**，不是風格，釘了測試。
///
/// Warning: **為什麼錯那一檔不能也畫個記號。** 在 CJK 等寬字體（LXGW 文楷 Mono GB）裏
/// 量過：一格 7.5px，而 `●`/`⬤`/`■`/`▮`/`◉` **全是 15px，整整兩格**；一格寬
/// 的只有 `•` `·` `@` `#` `0` `O` `o` `Q` `*`，**沒有一個是大的實心圓**。
/// helix 四檔都寫 `●` 只換顏色（`helix-view/src/gutter.rs` 的 `diagnostic`），它在拉丁字體裏
/// 剛好一格又大又圓——**那個辦法在中文字體下不存在**。鋪滿繞開了整件事：一格就
/// 是一格，不可能溢出，也不可能被裁掉半邊。
pub(crate) fn problem_cell(
    severity: yumete_core::problem::Severity,
    ink: crate::theme::Palette,
    band: Style,
) -> Span<'static> {
    use crate::theme::Accent;
    use yumete_core::problem::Severity;
    // `·` 是 East Asian **Ambiguous**：終端自己說它算幾格（啓動時問來的），說兩
    // 格就退回 `.`——ASCII，任何字體下都是一格。`!` 與 `i` 本來就是 ASCII。
    let narrow = yumete_cjk::char_width('·') == 1;
    let (ground, glyph, ink_of) = match severity {
        // 朱——一塊滿的顏色，上面什麽都不寫。
        Severity::Error => (ink.mark(), " ", None),
        Severity::Warn => (ink.short_wash(Accent::Amber), "!", Some(ink.amber())),
        Severity::Note => (ink.short_wash(Accent::Azure), "i", Some(ink.azure())),
        // 最輕的那一檔不借品色：一塊最安靜的地，字和行號同色。四個品色都用掉了
        // 而它是「你也許想知道」——給它一個顏色，就等於說它和警告一樣要緊。
        Severity::Hint => (
            ink.at(yumete_config::rung::HEAD),
            match narrow {
                true => "·",
                false => ".",
            },
            Some(ink.furniture()),
        ),
    };
    // `band` 是這一格本來那張紙（或者 `:view-numbers-fill` 的那一條）——這裏整格
    // 都塗掉了，所以它只剩下不被用到。
    let _ = band;
    let style = Style::default().bg(ground);
    Span::styled(
        glyph,
        match ink_of {
            Some(colour) => style.fg(colour),
            None => style,
        },
    )
}
