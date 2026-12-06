//! The proofreading checks (`:check-*`, `:words`) and the walks through their
//! listings (`]q`), and counting: the live count, the ledger and the count panel.

use super::*;

/// **進度那個數字是按行數出來的，而且和一次抄一整份數出來的一樣**（#343）。
///
/// Warning: 存檔不把整個 rope 抄成 `String` 再抄成 `Vec<char>`——八 MB 的稿子每存
/// 一次會多四十 MB 的拷貝。按行走，要驗的是**答案與整份抄出來的一樣**：注音標記
/// 只算它底下那幾個字，跨行也不許把行首行尾算漏。
#[test]
fn the_ledger_counts_off_the_rope_and_gets_the_same_number() {
    let dir = tmp().join(format!("yumete-han-rope-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("一.md");
    // 三行：注音那一組只算底下的「永和」，`えいわ` 不是字；空行不算。
    let text = "春天<ruby>永和<rt>えいわ</rt></ruby>來了。\n\n河水很涼。\n";
    std::fs::write(&file, text).unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&file).unwrap();
    ed.execute(":count-target 2000").unwrap();
    ed.execute(":w").unwrap();

    let ledger = dir.join(".yumete").join("progress.tsv");
    let log = crate::progress::Log::from_text(&std::fs::read_to_string(&ledger).unwrap());
    // 春天 2 ＋ 永和 2 ＋ 來了 2 ＋ 河水很涼 4 ＝ 10。
    assert_eq!(log.rows[0].now, 10, "{:?}", log.rows);
    // `:count` 走的是另一條路（一次抄整份），兩邊必須說同一個數。
    ed.execute(":count").unwrap();
    assert!(ed.status().contains("10"), "{}", ed.status());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **別處的檔不進這本書的進度賬**。
///
/// `note_progress` 不只問「有没有這本賬」，也問「這一份在不在這本書裏」——否則書
/// 開着的時候隨手存一個別處的檔，那個檔名就進了寫稿人的寫作進度，而「目標 2000」
/// 那個數就是照這本賬算的。這個倉自己就是例子：`cargo test` 在 `$TMPDIR` 裏存臨時
/// 檔，而測試進程的 cwd 在倉裏，`root()` 算成這個倉，`yumete-editor-write-<pid>.md`
/// 不許混進 `.yumete/progress.tsv` 的章節中間。
#[test]
fn a_file_from_somewhere_else_does_not_enter_this_book_s_ledger() {
    let dir = tmp().join(format!("yumete-ledger-{}", std::process::id()));
    let away = tmp().join(format!("yumete-ledger-away-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&away);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&away).unwrap();
    let mine = dir.join("第一章.md");
    let theirs = away.join("別處的.md");
    std::fs::write(&mine, "那年冬天\n").unwrap();
    std::fs::write(&theirs, "不相干的字\n").unwrap();

    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&mine).unwrap();
    ed.execute(":count-target 2000").unwrap();
    ed.execute(":w").unwrap();

    // 書裏那一份記上了。
    let ledger = dir.join(".yumete").join("progress.tsv");
    let text = std::fs::read_to_string(&ledger).unwrap();
    assert!(text.contains("第一章.md"), "{text}");

    // 別處那一份，存一百遍也不許進來。
    ed.open_file(&theirs).unwrap();
    ed.execute(":w").unwrap();
    let text = std::fs::read_to_string(&ledger).unwrap();
    assert!(!text.contains("別處的.md"), "別處的檔進了這本賬：{text}");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&away);
}

/// 寫作進度 — the ledger is opened by asking, kept by saving (#244).
#[test]
fn the_book_keeps_a_ledger_of_what_was_written_today() {
    let dir = tmp().join(format!("yumete-progress-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("第一章.md");
    std::fs::write(&file, "春天來了。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&file).unwrap();
    let ledger = dir.join(".yumete").join("progress.tsv");

    // **Nothing is written until the writer asks for it.** A save into a
    // directory that never heard of yumete leaves no ledger behind.
    ed.execute(":w").unwrap();
    assert!(!ledger.exists(), "a save alone made {}", ledger.display());

    // `:count-target` opens it, and says where it went.
    ed.execute(":count-target 2000").unwrap();
    assert!(ledger.is_file(), "{}", ed.status());
    assert!(ed.status().contains("2000"), "{}", ed.status());

    // Four 字 written and saved: the row runs 4 → 8, because the session
    // opened the file with four and 。 is not a 字.
    press(&mut ed, "A河水很涼。\u{1b}");
    ed.execute(":w").unwrap();
    let text = std::fs::read_to_string(&ledger).unwrap();
    let log = crate::progress::Log::from_text(&text);
    assert_eq!(log.target, Some(2000), "{text}");
    assert_eq!(log.rows.len(), 1, "{text}");
    assert_eq!(log.rows[0].start, 4, "{text}");
    assert_eq!(log.rows[0].now, 8, "{text}");
    assert_eq!(log.rows[0].file, "第一章.md", "{text}");

    // And `:count-progress` reports it against the target, with a listing of the
    // days behind it.
    ed.execute(":count-progress").unwrap();
    assert!(ed.status().contains("2000"), "{}", ed.status());
    assert!(ed.status().contains('4'), "{}", ed.status());
    assert!(
        ed.current_buffer().text().contains(&log.rows[0].date),
        "{}",
        ed.current_buffer().text()
    );

    // Read from inside that listing — which has no file name of its own —
    // it still answers about the book.
    ed.execute(":count-progress").unwrap();
    assert!(ed.status().contains("2000"), "{}", ed.status());

    // `:count-target off` keeps the days and drops the target.
    ed.execute(":count-target off").unwrap();
    let log = crate::progress::Log::from_text(&std::fs::read_to_string(&ledger).unwrap());
    assert_eq!(log.target, None);
    assert_eq!(log.rows.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn counting_separates_han_from_characters() {
    let mut ed = typed("春江潮水連海平，海上明月共潮生。\n\n江流宛轉繞芳甸。");
    ed.execute(":count").unwrap();
    let report = ed.status().to_string();
    // 21 漢字, plus three marks; two paragraphs, the blank line not counted.
    assert_eq!(
        report,
        say!("count.report", say!("count.whole-file"), 21, 21, 24, 2),
        "{report}"
    );
}

#[test]
fn counting_a_selection_measures_the_scene_not_the_book() {
    let mut ed = typed("春江潮水連海平");
    press(&mut ed, "gg");
    press(&mut ed, "vl"); // 春江 selected
    ed.execute(":wc").unwrap();
    let report = ed.status().to_string();
    assert!(report.starts_with("選區"), "{report}");
    assert!(report.contains("漢字 2"), "{report}");
}

#[test]
fn the_numbers_a_chapter_is_counted_by() {
    use super::chinese_number as n;
    assert_eq!(n("一"), Some(1));
    assert_eq!(
        n("十"),
        Some(10),
        "a unit with nothing in front of it is one"
    );
    assert_eq!(n("十一"), Some(11));
    assert_eq!(n("五十"), Some(50));
    assert_eq!(n("一百二十"), Some(120));
    assert_eq!(n("一百零八"), Some(108));
    assert_eq!(n("38"), Some(38));
    // 萬 and the full-width digits are not numbers this will guess at.
    assert_eq!(n("一萬"), None);
    assert_eq!(n("１２"), None);
}

#[test]
fn a_hit_list_belongs_to_the_document_it_was_found_in() {
    // The worst thing this editor could hold: a list of char offsets with
    // no owner, holding `n` and `N`, surviving a buffer switch and an
    // edit. 「第 3/78 處」 could be said about a character in a chapter
    // that was never searched — and the next `d` deleted it.
    let mut ed = typed("那年冬天。\n那年夏天。\n");
    ed.goto_line(1);
    press(&mut ed, "g/");
    assert!(ed.current_hit().is_some(), "{}", ed.status());

    // Another file: the hits do not follow, and `n` goes back to `/`.
    ed.execute("new").unwrap();
    ed.current_buffer_mut()
        .insert(0, "完全不相干的一行。\n")
        .expect("the fixture buffer is writable");
    assert_eq!(ed.current_hit(), None, "another document, no hits");
    let before = ed.cursor();
    ed.on_key(Key::Char('n'));
    assert_eq!(ed.current_hit(), None);
    assert!(!ed.status().contains("處"), "{}", ed.status());
    let _ = before;

    // …and an edit retires them rather than moving them: an offset into
    // the text as it was is not a shorter answer, it is a wrong one.
    ed.execute("buffer-previous").unwrap();
    assert!(ed.current_hit().is_some(), "back where they were found");
    ed.on_key(Key::Char('i'));
    ed.on_key(Key::Char('甲'));
    ed.on_key(Key::Esc);
    assert_eq!(ed.current_hit(), None, "the text moved under them");
}

/// `:check-usage` answers as a jumpable listing, and the count in the
/// status line has to be a count of what the listing holds.
#[test]
fn check_usage_lists_the_slips_and_says_when_it_stopped_listing() {
    let mut ed = typed("那裏很冷。\n他站在裏面。\n她走進屋裡。\n");
    assert!(ed.execute("check-usage").is_ok());
    let out = ed.current_buffer().text();
    assert!(
        out.starts_with("3: ") && out.contains('裡') && out.contains('裏'),
        "{out}"
    );
    assert!(ed.status().contains('1'), "{}", ed.status());

    // Past `LISTING_LIMIT` the buffer holds the first five hundred, and the
    // status line names no number the screen cannot reach.
    let mut text = "那裏。\n".repeat(LISTING_LIMIT + 200);
    text.push_str(&"那裡。\n".repeat(LISTING_LIMIT + 1));
    let mut ed = loaded(&text);
    assert!(ed.execute("check-usage").is_ok());
    let lines = ed.current_buffer().text().lines().count();
    assert_eq!(lines, LISTING_LIMIT, "the listing stops at the limit");
    assert!(
        ed.status().contains(&LISTING_LIMIT.to_string())
            && !ed.status().contains(&(LISTING_LIMIT + 1).to_string()),
        "{}",
        ed.status()
    );
}

/// `:word-habit` ranks by surprisal, not by count — so the word every text
/// is not the answer, and the word this one leans on is (#242).
#[test]
fn words_reports_what_is_said_more_than_prose_says_it_and_never_says_de() {
    // A table where 的 is common and 然後 is not, so a text that says 然後
    // as often as 的 has one habit word and not two.
    let dict = DictionarySegmenter::from_text("的\t100000\n然後\t100\n好的\t100000\n", 1);
    let mut ed = typed("然後好的然後好的然後好的然後好的\n");
    ed.set_segmenter(Box::new(dict));
    assert!(ed.execute("word-habit").is_ok());
    let out = ed.current_buffer().text();
    assert!(out.contains("然後"), "{out}");
    assert!(
        !out.contains("好的"),
        "the word prose says just as often: {out}"
    );
    assert!(ed.status().contains('1'), "{}", ed.status());
}

/// The fallback segmenter has no frequencies, and the answer to
/// 「為什麼一個字都没有」 has to be a sentence rather than an empty listing.
#[test]
fn words_without_a_frequency_table_says_so_instead_of_listing_nothing() {
    let mut ed = typed("然後好的然後好的然後好的\n");
    ed.set_segmenter(Box::new(CategorySegmenter));
    let before = ed.current_buffer().text();
    assert!(ed.execute("word-habit").is_ok());
    assert_eq!(ed.current_buffer().text(), before, "no listing buffer");
    assert!(ed.status().contains("詞頻"), "{}", ed.status());
}

/// `:check-charset` reports the character no standard carries — once,
/// however many times it was written (#240).
#[test]
fn check_charset_reports_each_character_once() {
    let mut ed = with_toy_reader("漢字龘\n𠮷很難𠮷\n");
    assert!(ed.execute("check-charset").is_ok());
    let out = ed.current_buffer().text();
    assert_eq!(out.lines().count(), 1, "one line per character: {out}");
    assert!(out.contains('𠮷') && out.starts_with("2: "), "{out}");
    assert!(out.contains('2'), "how many times, not just where: {out}");
    // 龘 is rare — `:ruby-auto rare` annotates it — but 古籍 is a standard
    // and carries it, so it is not this command's finding.
    assert!(!out.contains('龘'), "{out}");

    let mut ed = typed("漢字");
    assert!(ed.execute("check-charset").is_ok());
    assert!(!ed.status().is_empty(), "no 字集 data is worth saying");
}

/// The block name is not the tags, however many hyphens it has.
///
/// A character in no 字集 carries a field that is nothing but its block —
/// `CJK-B`, `CJK-A`, `假名擴展-A` — so the check must not take everything
/// before the first `-` as the 字集 marks: `CJK` is not empty, every such
/// character would be passed over, and a page of 擴展A would come back
/// 「每個字都在字集裏」, the one answer `:check-charset` exists to disprove.
#[test]
fn a_hyphen_in_the_block_name_is_not_a_charset_mark() {
    let mut ed = with_toy_reader(
        "𠮷
",
    );
    assert!(ed.execute("check-charset").is_ok());
    let out = ed.current_buffer().text();
    assert!(
        out.contains('𠮷'),
        "the character in no 字集 is the finding: {out}"
    );
    assert!(out.contains("CJK-B"), "and the block is named whole: {out}");
}

/// 〇 and 々 are in no 字集 list and in every CJK font, so they are not a
/// typesetting risk — and 二〇二五年 would otherwise put 〇 at the top of the
/// findings for most manuscripts.
#[test]
fn the_year_digit_is_not_a_finding() {
    let mut ed = with_toy_reader(
        "二〇二五年，人々。
",
    );
    let before = ed.buffer_count();
    assert!(ed.execute("check-charset").is_ok());
    assert_eq!(ed.buffer_count(), before, "clean: no listing");
}

/// `:check-punct` answers in the same jumpable shape, and the finding that
/// matters — the 「 nothing closes — is the one no eye finds (#238).
#[test]
fn check_punct_finds_the_quote_that_never_closes() {
    let mut ed = typed("他說,好。\n她問：「你回來了。\n這一行没事。\n");
    assert!(ed.execute("check-punct").is_ok());
    let out = ed.current_buffer().text();
    assert!(out.starts_with("1: ") && out.contains('，'), "{out}");
    assert!(out.contains("\n2: ") && out.contains('」'), "{out}");
    assert_eq!(out.lines().count(), 2, "{out}");

    // Nothing to say is said, rather than an empty buffer being opened.
    let mut ed = typed("他說：「好。」\n圓周率是 3.14。\n");
    let before = ed.buffer_count();
    assert!(ed.execute("check-punct").is_ok());
    assert_eq!(ed.buffer_count(), before, "clean: no listing");
}

#[test]
fn the_word_command_is_one_subject_from_three_sides() {
    let mut ed = Editor::new();
    // 標記: one choice, `off` among the ways, and it **reports itself** when
    // none is said（裸的報告，帶參數的纔設）。
    assert!(!ed.segmentation_visible());
    ed.execute(":word-mark line").unwrap();
    assert!(ed.segmentation_visible());
    ed.execute(":word-mark").unwrap();
    assert!(ed.segmentation_visible(), "裸的不許撥動它");
    assert_eq!(ed.status(), say!("word.mark-line"));
    ed.execute(":word-mark off").unwrap();
    assert!(!ed.segmentation_visible());
    ed.execute(":word-mark").unwrap();
    assert!(!ed.segmentation_visible(), "裸的不許撥動它");
    assert_eq!(ed.status(), say!("word.tint-off"));

    // 粒度: it says which, and it takes which.
    ed.execute(":word-level").unwrap();
    assert!(ed.status().contains("balanced"), "{}", ed.status());
    ed.execute(":word-level strict").unwrap();
    assert_eq!(ed.word_level(), yumete_cjk::WordLevel::Strict);
    assert!(ed.status().contains("strict"), "{}", ed.status());

    // 詞表: `:word` reports what is in force rather than doing anything.
    ed.execute(":word").unwrap();
    assert!(ed.status().contains("分詞"), "{}", ed.status());

    // …and reload is a question for the front end, which owns the IME.
    ed.execute(":word-list-reload").unwrap();
    assert!(ed.take_words_request(), "the front end is asked to rebuild");
}

#[test]
fn ruby_markup_is_not_counted_as_writing() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "<ruby>永和<rt>えいわ</rt></ruby>九年，歲在癸丑。")
        .expect("the fixture buffer is writable");
    ed.execute(":count").unwrap();
    let report = ed.status().to_string();
    // 永和九年歲在癸丑 is eight 字; the tags are not writing.
    assert!(report.contains("字詞 8"), "{report}");
    assert!(report.contains("漢字 8"), "{report}");
    assert!(report.contains("字符 10"), "{report}");
}

#[test]
fn the_two_ideographs_outside_the_unified_blocks_count_as_字() {
    let mut ed = Editor::new();
    ed.current_buffer_mut()
        .insert(0, "二〇二五年")
        .expect("the fixture buffer is writable");
    ed.execute(":count").unwrap();
    let report = ed.status().to_string();
    assert!(report.contains("漢字 5"), "{report}");
}

/// **`:check-names`: the one place a name came out a homophone.**
///
/// `:check-usage` settles 裏 against 裡 because both spellings are in a list.
/// A proper name is in nobody's list — so this asks the book's own 百科, and
/// the reading table, which is what tells a typo from a different word.
#[test]
fn check_names_finds_a_wiki_name_written_one_homophone_out() {
    /// 亭/停 are `ting`, 路 is `lu` — the two characters this test turns on.
    struct Sounds;
    impl yumete_cjk::Reader for Sounds {
        fn read(&self, word: &str) -> Option<Vec<String>> {
            let one = |c: char| match c {
                '亭' | '停' => Some("ting"),
                '塵' => Some("chen"),
                '返' => Some("fan"),
                '路' => Some("lu"),
                _ => None,
            };
            word.chars().map(|c| one(c).map(str::to_string)).collect()
        }
        fn available(&self) -> bool {
            true
        }
    }

    let dir = tmp().join(format!("yumete-check-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(dir.join(".yumete/wiki.md"), "## 醉翁亭\n一座亭子。\n").unwrap();
    std::fs::write(
        dir.join("第一章.md"),
        "他到醉翁亭。\n那天在醉翁停等了很久。\n後來走上醉翁路。\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.reload_project_words();

    // Warning: **Without readings it says so and reports nothing** — 「one character
    // different」 in Chinese is most of the vocabulary.
    ed.execute(":check-names").unwrap();
    assert!(
        ed.status().contains("讀音") || ed.status().contains("读音"),
        "{}",
        ed.status()
    );

    ed.set_reader(Box::new(Sounds));
    ed.execute(":check-names").unwrap();
    let listing = ed.current_buffer().text();
    assert!(
        listing.contains("醉翁停"),
        "the homophone is found: {listing}"
    );
    assert!(
        listing.contains("醉翁亭"),
        "and what the wiki has: {listing}"
    );
    assert_eq!(
        listing.lines().count(),
        1,
        "醉翁路 is a different word: {listing}"
    );
    assert!(listing.contains("2: "), "with the line it is on: {listing}");
    std::fs::remove_dir_all(&dir).ok();
}

/// 年/念 are `nian`; nothing else in the test needs a sound.
struct NianSounds;

impl yumete_cjk::Reader for NianSounds {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        let one = |c: char| match c {
            '年' | '念' => Some("nian"),
            _ => None,
        };
        word.chars().map(|c| one(c).map(str::to_string)).collect()
    }
    fn available(&self) -> bool {
        true
    }
}

/// A small book: 沈鹤年 in the wiki, 青石镇 in `words.txt`, two chapters
/// under `卷一/`, and a `.txt` the project index does not read.
fn a_book_of_names(tag: &str) -> (Editor, std::path::PathBuf) {
    let dir = tmp().join(format!("yumete-check-names-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(
        dir.join(".yumete/wiki.md"),
        "## 沈鹤年\n镇上的郎中，又写作瀋鶴年。\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(".yumete/words.txt"),
        "# People\n\n# Places\n青石镇\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("卷一/第一章.md"),
        "沈鹤年到了青石镇。\n瀋鶴年又来了。\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("卷一/第二章.md"),
        "他在青石鎮住下。\n沈鹤念走了。\n",
    )
    .unwrap();
    std::fs::write(dir.join("札记.txt"), "瀋鶴年。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.reload_project_words();
    ed.set_reader(Box::new(NianSounds));
    (ed, dir)
}

/// **`:check-names` reads the current file; `:check-names book` the book.**
///
/// The book is the project index's set — Markdown under the root, the wiki's
/// own pages left out (the entry above writes 瀋鶴年 on purpose) — and the
/// listing names each file, so `gf` goes there.
#[test]
fn check_names_book_reads_every_chapter_and_gf_goes_to_each() {
    let (mut ed, dir) = a_book_of_names("book");
    ed.execute(":check-names").unwrap();
    let here = ed.current_buffer().text();
    assert_eq!(here.lines().count(), 1, "this chapter only: {here}");
    assert!(
        here.starts_with("2: ") && here.contains("瀋鶴年") && here.contains("沈鹤年"),
        "{here}"
    );
    assert!(
        here.contains(&say!("check.names-reason-script")),
        "the reason is tagged: {here}"
    );

    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.execute(":check-names book").unwrap();
    let book = ed.current_buffer().text();
    let rows: Vec<&str> = book.lines().collect();
    assert_eq!(rows.len(), 3, "{book}");
    assert!(rows[0].starts_with("卷一/第一章.md:2:"), "{book}");
    assert!(
        rows[1].starts_with("卷一/第二章.md:1:") && rows[1].contains("青石鎮"),
        "words.txt is a source: {book}"
    );
    assert!(
        rows[2].starts_with("卷一/第二章.md:2:")
            && rows[2].contains(&say!("check.names-reason-sound")),
        "{book}"
    );
    assert!(
        !book.contains("郎中"),
        "the wiki's own page is not the book: {book}"
    );
    assert!(ed.status().contains('3'), "{}", ed.status());

    press(&mut ed, "jj");
    press(&mut ed, "gf");
    assert_eq!(ed.current_buffer().display_name(), "第二章.md");
    assert_eq!(ed.cursor_line(), 1);
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:check-spelling`: one row per English word the dictionary lacks**, at
/// its first line with its count; Chinese, code, an address and acronyms are
/// not asked about, and a word in `.yumete/words.txt` is accepted.
#[test]
fn check_spelling_lists_each_unknown_word_once_and_accepts_words_txt() {
    let dir = tmp().join(format!("yumete-check-spelling-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    std::fs::write(
        dir.join("garden.md"),
        "# A Garden Diary\n\n今天在花园里种了tomatos和basil。\nThe weathr was fine, and the Tomatos grew.\nSee `let recieve = 1;` and https://exmaple.com/wrod for the JSON and LaTeX notes.\nWenlan came by.\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("garden.md")).unwrap();
    ed.reload_project_words();
    ed.execute(":check-spelling").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "3: tomatos (×2)\n4: weathr (×1)\n6: Wenlan (×1)\n"
    );
    assert_eq!(ed.status(), say!("check.spelling-found", 3));
    press(&mut ed, "j");
    press(&mut ed, "gf");
    assert_eq!(ed.current_buffer().display_name(), "garden.md");
    assert_eq!(ed.cursor_line(), 3, "gf goes to the row's line");

    std::fs::write(dir.join(".yumete/words.txt"), "# People\nWenlan\n").unwrap();
    ed.reload_project_words();
    ed.execute(":check-spelling").unwrap();
    let listing = ed.current_buffer().text();
    assert!(
        !listing.contains("Wenlan"),
        "words.txt is accepted: {listing}"
    );
    assert_eq!(listing.lines().count(), 2, "{listing}");
    std::fs::remove_dir_all(&dir).ok();
}

/// **`:check-spelling book`** reads the book's Markdown files, counts a word
/// across all of them at its first place, and `]q` walks the rows.
#[test]
fn check_spelling_book_counts_across_chapters_and_bracket_q_walks_them() {
    let dir = tmp().join(format!("yumete-check-spelling-book-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join("卷一/第一章.md"), "He wrote a lettr.\n").unwrap();
    std::fs::write(
        dir.join("卷一/第二章.md"),
        "Another lettr came.\nThen a parcle.\n",
    )
    .unwrap();
    std::fs::write(dir.join("札记.txt"), "mispelt\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.execute(":check-spelling").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "1: lettr (×1)\n",
        "this file only"
    );
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.execute(":check-spelling book").unwrap();
    assert_eq!(
        ed.current_buffer().text(),
        "卷一/第一章.md:1: lettr (×2)\n卷一/第二章.md:2: parcle (×1)\n"
    );
    let at = |ed: &Editor| {
        (
            ed.current_buffer().display_name().to_string(),
            ed.cursor_line(),
        )
    };
    press(&mut ed, "]q");
    assert_eq!(at(&ed), ("第一章.md".to_string(), 0));
    press(&mut ed, "]q");
    assert_eq!(at(&ed), ("第二章.md".to_string(), 1));
    std::fs::remove_dir_all(&dir).ok();
}

/// **`]q` `[q` walk the last listing from the file being fixed**, across
/// files, under both keymaps; at either end they stop and say so.
#[test]
fn bracket_q_walks_a_book_listing_across_files() {
    for keymap in ["helix", "vim"] {
        let (mut ed, dir) = a_book_of_names(&format!("walk-{keymap}"));
        ed.execute(&format!(":keymap {keymap}")).unwrap();
        ed.execute(":check-names book").unwrap();
        let at = |ed: &Editor| {
            (
                ed.current_buffer().display_name().to_string(),
                ed.cursor_line(),
            )
        };
        press(&mut ed, "]q");
        assert_eq!(
            at(&ed),
            ("第一章.md".to_string(), 1),
            "{keymap}: the first row is the first result"
        );
        assert_eq!(ed.status(), say!("listing.at", 1, 3));
        press(&mut ed, "]q");
        assert_eq!(at(&ed), ("第二章.md".to_string(), 0), "{keymap}");
        press(&mut ed, "]q");
        assert_eq!(at(&ed), ("第二章.md".to_string(), 1), "{keymap}");
        press(&mut ed, "]q");
        assert_eq!(
            ed.status(),
            say!("listing.no-more"),
            "{keymap}: no wrapping"
        );
        assert_eq!(
            at(&ed),
            ("第二章.md".to_string(), 1),
            "{keymap}: it stays put"
        );
        press(&mut ed, "[q");
        assert_eq!(at(&ed), ("第二章.md".to_string(), 0), "{keymap}");
        press(&mut ed, "[q");
        assert_eq!(at(&ed), ("第一章.md".to_string(), 1), "{keymap}");
        press(&mut ed, "[q");
        assert_eq!(ed.status(), say!("listing.no-more"), "{keymap}");
        assert_eq!(at(&ed), ("第一章.md".to_string(), 1), "{keymap}");
        std::fs::remove_dir_all(&dir).ok();
    }
}

/// A count goes that many results, and as far as there is when fewer are
/// left (Vim's `:5cnext`); `]Q` `[Q` go to the last and the first, or with a
/// count to that one.
#[test]
fn bracket_q_takes_a_count_and_capital_q_goes_to_the_ends() {
    let (mut ed, dir) = a_book_of_names("walk-count");
    ed.execute(":check-names book").unwrap();
    let at = |ed: &Editor| {
        (
            ed.current_buffer().display_name().to_string(),
            ed.cursor_line(),
        )
    };
    press(&mut ed, "2]q");
    assert_eq!(at(&ed), ("第二章.md".to_string(), 0));
    press(&mut ed, "5]q");
    assert_eq!(at(&ed), ("第二章.md".to_string(), 1), "as far as there is");
    assert_eq!(ed.status(), say!("listing.at", 3, 3));
    press(&mut ed, "[Q");
    assert_eq!(at(&ed), ("第一章.md".to_string(), 1));
    press(&mut ed, "ga");
    assert_eq!(
        ed.current_buffer().display_name(),
        "第二章.md",
        "ga skips the listing walked through"
    );
    press(&mut ed, "[Q");
    ed.on_key(Key::Ctrl('o'));
    assert_eq!(
        at(&ed),
        ("第二章.md".to_string(), 1),
        "C-o comes back from a result, not to the listing"
    );
    press(&mut ed, "]Q");
    assert_eq!(at(&ed), ("第二章.md".to_string(), 1));
    press(&mut ed, "2[Q");
    assert_eq!(at(&ed), ("第二章.md".to_string(), 0), "the second result");
    press(&mut ed, "]Q");
    press(&mut ed, "2]Q");
    assert_eq!(
        at(&ed),
        ("第二章.md".to_string(), 0),
        "the second result, from either end"
    );
    press(&mut ed, "2[q");
    assert_eq!(
        ed.status(),
        say!("listing.at", 1, 3),
        "one step back is all there is"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A one-file listing names its rows by line number only: the walk goes
/// down that file, passing over a heading and a blank line. `gf` in the
/// listing moves the walk to the row it followed.
#[test]
fn bracket_q_walks_a_one_file_listing_and_follows_gf() {
    let dir = tmp().join(format!("yumete-walk-one-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "甲\n乙\n丙\n丁\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("a.md")).unwrap();
    ed.show_listing(
        "# 單子\n1: 甲\n\n3: 丙\n4: 丁\n".to_string(),
        "單子".to_string(),
    );
    let listing = ed.current_buffer().id();
    press(&mut ed, "]q");
    assert_eq!(
        (ed.current_buffer().display_name(), ed.cursor_line()),
        ("a.md".to_string(), 0)
    );
    press(&mut ed, "]q");
    assert_eq!(ed.cursor_line(), 2, "the blank row is passed over");
    // Into the listing, onto the last row, and `gf` there.
    let index = ed.buffers.iter().position(|b| b.id() == listing).unwrap();
    ed.show_buffer(index);
    assert_eq!(
        ed.cursor_line(),
        3,
        "the listing's cursor is where the walk is"
    );
    press(&mut ed, "j");
    press(&mut ed, "gf");
    assert_eq!(ed.cursor_line(), 3);
    press(&mut ed, "]q");
    assert_eq!(
        ed.status(),
        say!("listing.no-more"),
        "gf made the last row the current one"
    );
    press(&mut ed, "[q");
    assert_eq!(ed.cursor_line(), 2);
    std::fs::remove_dir_all(&dir).ok();
}

/// With no listing, with a listing that has nothing to go to, and with the
/// listing closed, `]q` says which.
#[test]
fn bracket_q_says_when_there_is_no_list_to_walk() {
    let dir = tmp().join(format!("yumete-walk-none-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "甲\n乙\n").unwrap();
    let mut ed = Editor::new();
    ed.open_file(dir.join("a.md")).unwrap();
    press(&mut ed, "]q");
    assert_eq!(ed.status(), say!("listing.none"));
    press(&mut ed, "[Q");
    assert_eq!(ed.status(), say!("listing.none"));

    ed.show_listing("# 說明\n沒有行號的一行\n".to_string(), "說明".to_string());
    press(&mut ed, "]q");
    assert_eq!(ed.status(), say!("listing.no-results"));

    ed.show_listing("2: 乙\n".to_string(), "單子".to_string());
    ed.execute(":buffer-close").unwrap();
    press(&mut ed, "]q");
    assert_eq!(ed.status(), say!("listing.closed"));
    std::fs::remove_dir_all(&dir).ok();
}

/// An unsaved edit counts in a book run, as `:grep` reads an open buffer.
#[test]
fn check_names_book_reads_an_open_buffer_as_it_stands() {
    let (mut ed, dir) = a_book_of_names("open");
    // Write the slip into the open chapter's first line and do not save.
    ed.execute(":keymap vim").unwrap();
    press(&mut ed, "ggI");
    press(&mut ed, "沈鹤念。");
    ed.on_key(Key::Esc);
    ed.execute(":check-names book").unwrap();
    let book = ed.current_buffer().text();
    assert!(
        book.contains("卷一/第一章.md:1:"),
        "the unsaved line is read: {book}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Without readings the three glyph reasons still run, and the status line
/// says the homophones were not looked at.
#[test]
fn check_names_without_readings_still_finds_the_traditional_spelling() {
    let (mut ed, dir) = a_book_of_names("deaf");
    ed.set_reader(Box::new(yumete_cjk::NoReader));
    ed.execute(":check-names book").unwrap();
    let book = ed.current_buffer().text();
    assert_eq!(book.lines().count(), 2, "繁简 twice, 同音 skipped: {book}");
    assert!(
        ed.status().contains("读音") || ed.status().contains("讀音"),
        "{}",
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A stopwatch: `:check-names book` over ~2 MB of generated chapters, 300
/// names (100 wiki entries, 200 in `words.txt`), one name in five written in
/// 繁體 and one in twenty a homophone out.
#[test]
#[ignore = "a stopwatch, not a test"]
fn check_names_book_on_two_megabytes() {
    let dir = tmp().join(format!("yumete-check-names-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".yumete")).unwrap();
    let mut seed: u64 = 7;
    let mut next = move |n: u32| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as u32) % n
    };
    let pool: Vec<char> = (0x4E00u32..0x4E00 + 3000)
        .filter_map(char::from_u32)
        .collect();
    let mut names: Vec<String> = vec!["沈鹤年".into(), "青石镇".into()];
    while names.len() < 300 {
        let len = 2 + next(3) as usize;
        names.push(
            (0..len)
                .map(|_| pool[next(pool.len() as u32) as usize])
                .collect(),
        );
    }
    let wiki: String = names[..100].iter().map(|n| format!("## {n}\n")).collect();
    let words: String = names[100..].iter().map(|n| format!("{n}\n")).collect();
    std::fs::write(dir.join(".yumete/wiki.md"), wiki).unwrap();
    std::fs::write(dir.join(".yumete/words.txt"), words).unwrap();
    let mut bytes = 0usize;
    for chapter in 0..60 {
        let mut text = String::new();
        while text.len() < 35_000 {
            for _ in 0..40 {
                text.push(pool[next(pool.len() as u32) as usize]);
            }
            match next(20) {
                0..=3 => text.push_str("瀋鶴年"),
                4 => text.push_str("沈鹤念"),
                _ => text.push_str(&names[next(names.len() as u32) as usize]),
            }
            text.push_str("。\n");
        }
        bytes += text.len();
        std::fs::write(dir.join(format!("第{chapter:02}章.md")), text).unwrap();
    }
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第00章.md")).unwrap();
    ed.reload_project_words();
    ed.set_reader(Box::new(NianSounds));
    let at = std::time::Instant::now();
    ed.execute(":check-names book").unwrap();
    println!(
        "{bytes} bytes in 60 files, 300 names: {:?}; {}",
        at.elapsed(),
        ed.status()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// `:check-names` with nothing to compare against says where names come from.
#[test]
fn check_names_with_no_names_says_so() {
    let mut ed = typed("沈鹤年。\n");
    ed.execute(":check-names").unwrap();
    assert_eq!(ed.status(), say!("check.names-none"));
}

/// A 詞頻表 of thirty rows for `:check-typo`: 的 for the scale, every
/// character a word, and the few words the tests turn on.
fn typo_words() -> DictionarySegmenter {
    DictionarySegmenter::from_text(
        "的 4000000\n在 1000000\n再 300000\n地 300000\n得 300000\n和 500000\n都 300000\n要 300000\n\
         大 300000\n家 300000\n大家 100000\n接 100000\n勵 200\n厲 3000\n再接再厲 9000\n\
         繼 50000\n續 50000\n繼續 50000\n努 300\n力 200000\n努力 60000\n\
         權 40000\n利 60000\n權利 30000\n權力 30000\n快 100000\n樂 100000\n快樂 50000\n跑 40000\n",
        1,
    )
}

/// 勵/厲/力/利 are `lì`, 再/在 `zài`, 的/得 `de`, 地 `dì`.
struct TypoSounds;

impl yumete_cjk::Reader for TypoSounds {
    fn read(&self, word: &str) -> Option<Vec<String>> {
        let one = |c: char| match c {
            '勵' | '厲' | '力' | '利' => Some("lì"),
            '再' | '在' => Some("zài"),
            '的' | '得' => Some("de"),
            '地' => Some("dì"),
            '接' => Some("jiē"),
            _ => None,
        };
        word.chars().map(|c| one(c).map(str::to_string)).collect()
    }
    fn available(&self) -> bool {
        true
    }
}

/// **`:check-typo`: a run no word list knows, one homophone from a common
/// word** (#1070). 權利/權力 are both words and 的/地/得 are left alone, so
/// of three lines one is listed, and `gf` goes to it.
#[test]
fn check_typo_lists_the_homophone_slip_and_nothing_else() {
    let dir = tmp().join(format!("yumete-check-typo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("第一章.md"),
        "權利和權力都要。\n大家再接再勵，繼續努力。\n快樂的跑，快樂地跑，快樂得跑。\n```\n再接再勵\n```\n",
    )
    .unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("第一章.md")).unwrap();
    ed.set_segmenter(Box::new(typo_words()));
    ed.set_reader(Box::new(TypoSounds));
    ed.execute(":check-typo").unwrap();
    let listing = ed.current_buffer().text();
    assert_eq!(
        listing,
        say!("check.typo-slip", 2, "再接再勵", "「再接再厲」") + "\n",
        "the fence is not read"
    );
    assert_eq!(ed.status(), say!("check.typo-found", 1));
    press(&mut ed, "gf");
    assert_eq!(ed.current_buffer().display_name(), "第一章.md");
    assert_eq!(ed.cursor_line(), 1, "gf goes to the row's line");
    std::fs::remove_dir_all(&dir).ok();
}

/// `:check-typo book` reads every chapter, and a clean file says so.
#[test]
fn check_typo_book_reads_every_chapter() {
    let dir = tmp().join(format!("yumete-check-typo-book-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("卷一")).unwrap();
    std::fs::write(dir.join("卷一/第一章.md"), "大家繼續努力。\n").unwrap();
    std::fs::write(dir.join("卷一/第二章.md"), "大家要努勵。\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("卷一/第一章.md")).unwrap();
    ed.set_segmenter(Box::new(typo_words()));
    ed.set_reader(Box::new(TypoSounds));
    ed.execute(":check-typo").unwrap();
    assert_eq!(ed.status(), say!("check.typo-clean", "第一章.md"));
    ed.execute(":check-typo book").unwrap();
    let listing = ed.current_buffer().text();
    assert_eq!(
        listing,
        say!("check.typo-slip", "卷一/第二章.md:1", "努勵", "「努力」") + "\n"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Without 宇浩's tables `:check-typo` says so and lists nothing, as
/// `:word-habit` does: the fallback segmenter has no frequencies, and
/// without readings nothing sounds like anything.
#[test]
fn check_typo_without_the_tables_says_so() {
    let mut ed = typed("大家再接再勵。\n");
    let before = ed.current_buffer().text();
    ed.execute(":check-typo").unwrap();
    assert_eq!(ed.current_buffer().text(), before, "no listing buffer");
    assert_eq!(
        ed.status(),
        say!("check.typo-no-table", ed.words_in_force())
    );
    // Frequencies but no readings is still not enough.
    ed.set_segmenter(Box::new(typo_words()));
    ed.execute(":check-typo").unwrap();
    assert_eq!(ed.current_buffer().text(), before);
    assert_eq!(
        ed.status(),
        say!("check.typo-no-table", ed.words_in_force())
    );
}

/// **The live count is counted again back in Normal mode**: in Insert mode
/// it stands, so a key typed does not count the book.
#[test]
fn the_live_count_waits_while_typing() {
    let mut ed = typed("那年冬天\n");
    assert_eq!(ed.live_count().map(|c| c.1), Some(4));
    press(&mut ed, "A");
    press(&mut ed, "下雪");
    assert_eq!(
        ed.live_count().map(|c| c.1),
        Some(4),
        "still the count from before the keys"
    );
    ed.on_key(Key::Esc);
    assert_eq!(
        ed.live_count().map(|c| c.1),
        Some(6),
        "exact out of Insert mode"
    );
}

/// **The live count and each heading's count**, by Word's rule: a 漢字 is
/// one and a Latin word is one.
#[test]
fn the_live_count_and_the_outline_count_by_words_and_han() {
    let mut ed = typed("# 第一章\n\n那年冬天下了雪。\n\n## 一\n\nHello world, again.\n\n# 第二章\n\n他說 OK 吧。\n");
    assert_eq!(ed.live_count(), Some((None, 21)));
    ed.goto_line(11);
    press(&mut ed, "x");
    assert_eq!(
        ed.live_count(),
        Some((Some(4), 21)),
        "the selected line, and the whole"
    );

    let dir = tmp().join(format!("yumete-outline-count-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    ed.open_sidebar_showing(&dir, crate::sidebar::View::Outline);
    let rows = ed
        .panel(crate::sidebar::Side::Left)
        .unwrap()
        .rows()
        .to_vec();
    assert_eq!(
        rows.iter().map(|r| r.aside.as_deref()).collect::<Vec<_>>(),
        vec![Some("11"), Some("3"), Some("4")],
        "a chapter counts its sections too"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **數漢字那條快路徑不許改答案**。
///
/// 出廠的 `ruby` 是 `Dialects::only(Html)`，「逐行物化再逐行拆注音」那一趟在 412
/// 萬行的檔上要 7.9 秒，而整份只有兩行帶 `<ruby`。所以先一趟便宜的掃描問「這裏面
/// 可能有注音嗎」，答不可能就一塊一塊地數——**兩條路的答案要一樣**。
#[test]
fn counting_han_skips_the_ruby_teardown_without_changing_the_answer() {
    let ed = Editor::new();
    let count = |text: &str| ed.units_in_rope(&ropey::Rope::from_str(text));
    assert_eq!(count("那年冬天"), 4, "沒有注音：一塊一塊地數");
    // Word's rule: a Latin word is one too.
    assert_eq!(count("abc 123\n"), 2, "two words, no 漢字");
    // 有注音的時候照舊拆：讀音那一半不算字數，底下那個字算。
    assert_eq!(
        count("<ruby>漢字<rt>かんじ</rt></ruby>"),
        2,
        "算底下那兩個字"
    );
    assert_eq!(count("<ruby>漢<rt>汉</rt></ruby>"), 1, "讀音裏的漢字不算");
    // 快路徑只看「有沒有可能」，所以一個假的 `<ruby` 也要走得通。
    assert_eq!(
        count("他寫了 <ruby 這三個字"),
        8,
        "不成組的標記不改答案：七個字和 ruby 一個詞"
    );
}

/// **The count panel and the way back to the hits name the keys in force**:
/// one table of commands for both keymaps, not a hand-written table per
/// keymap.
#[test]
fn the_count_panel_names_the_keys_of_the_keymap_in_use() {
    let rows = |ed: &Editor| match ed.hint() {
        Hint::Keys(_, rows) => rows.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let mut ed = typed("one\n");
    ed.on_key(Key::Char('3'));
    assert_eq!(rows(&ed), ["J", "gg", "G", "A-.", "gt gc gb", "…"]);
    let mut ed = typed("one\n");
    ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
    ed.on_key(Key::Char('3'));
    // vim's own `H M L` are its screen rows (the hand-written table said
    // `gt gc gb`, which had stopped being what the vim keymap binds).
    assert_eq!(rows(&ed), ["J", "gg", "G", ";", "H M L", "…"]);
    let mut ed = typed("one\n");
    let mut lines = HashMap::new();
    lines.insert("Q".to_string(), "join_selections".to_string());
    lines.insert("J".to_string(), "no_op".to_string());
    ed.set_key_aliases(lines);
    ed.on_key(Key::Char('3'));
    assert_eq!(rows(&ed)[0], "Q", "the reader's own key");
}

/// **`:genda-top-working` counts what `:word-discover-working` reads**: the
/// text files under the working directory, hidden and ignored ones left out,
/// and opens the page on the most frequent 漢字.
#[test]
fn genda_top_working_counts_the_working_directorys_text_files() {
    let dir = tmp().join(format!("yumete-genda-top-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.md"), "天天天地地人。\n").unwrap();
    std::fs::write(dir.join("b.txt"), "地人人和\n").unwrap();
    std::fs::write(dir.join(".hidden.md"), "鬼鬼鬼鬼鬼鬼\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "skip.md\n").unwrap();
    std::fs::write(dir.join("skip.md"), "略略略略略略\n").unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(dir.join("a.md")).unwrap();
    assert!(ed.execute("genda-top-working 3").is_ok(), "{}", ed.status());
    let (name, text) = ed.take_genda_article().expect("an article");
    // 天 3, 地 3, 人 3: a tie, by code point (人 U+4EBA, 地 U+5730, 天 U+5929).
    assert_eq!(text, "人地天");
    assert_eq!(name, say!("genda.top.working", 3));
    assert_eq!(ed.take_genda_asks(), vec![crate::genda::Ask::Open]);
    // The current file alone, and the default count.
    assert!(ed.execute("gt").is_ok(), "{}", ed.status());
    assert_eq!(
        ed.take_genda_article().map(|(_, t)| t).as_deref(),
        Some("天地人")
    );
    let _ = ed.take_genda_asks();
    // Nothing to count says so and opens nothing.
    ed.new_buffer();
    assert!(ed.execute("genda-top").is_ok(), "{}", ed.status());
    assert_eq!(ed.status(), say!("genda.top-empty"));
    assert!(ed.take_genda_asks().is_empty() && ed.take_genda_article().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
