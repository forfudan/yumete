//! **The command line, read**: every flag into one [`Cli`], or the exit code
//! the run ends with — `--help`, `--version` and `--docgen` end it there
//! with success, a line that cannot be read ends it with 2.

use std::process::ExitCode;

use yumete_config::Layout;
use yumete_core::search_panel::Case;

use crate::{docgen, parse_size, print_help, Grep, VERSION};

/// Warning: **`--files` 只認得走檔那幾個。** 別的是給式子用的，而檔名那一邊用的是
/// 挑選器的模糊匹配，根本沒有式子。給了就要說，不許**悄悄不生效**：`--help` 說
/// 「下面每一個都還管用」，說了假話比少一個功能壞。
///
/// 讀兩處：`--files` 還欠着詞的時候（那一句話要說對原因），與參數讀完之後。
pub(crate) const FOR_GREP_ONLY: [&str; 8] = [
    "--ignore-case",
    "--case-sensitive",
    "--word",
    "--regex",
    "--fixed",
    "--fuzzy",
    "--chinese",
    "--heading",
];

/// **The flags that take a value**, written `--grep 霜` or `--grep=霜`; the
/// value lands in [`Cli::value_of`].
const VALUE_FLAGS: [&str; 7] = [
    "--grep",
    "--files",
    "--export",
    "--out",
    "--import",
    "--syntax",
    "--encoding",
];

/// **The search's switches that take no value** (`--grep`, `--files`), and
/// what each sets.
type Set = fn(&mut Grep);
const SWITCHES: [(&str, Set); 12] = [
    ("--ignore-case", |g| g.case = Some(Case::Insensitive)),
    ("--case-sensitive", |g| g.case = Some(Case::Sensitive)),
    ("--word", |g| g.word = true),
    ("--regex", |g| g.regex = true),
    ("--fixed", |g| g.regex = false),
    ("--fuzzy", |g| g.fuzzy = true),
    // **兩件事，兩個開關**，字母與語意都同 rg：想搜 `.gitignore` 裏那幾個
    // 目錄的人，不必去撥一個名叫 `--hidden` 的旗標。
    ("--hidden", |g| g.hidden = true),
    ("--no-ignore", |g| g.ignored = true),
    // **缺省搜當前目錄**，和 rg 一樣；這一個往上搜到項目的根。
    ("--project", |g| g.project = true),
    ("--open", |g| g.open = true),
    ("--heading", |g| g.heading = Some(true)),
    ("--no-heading", |g| g.heading = Some(false)),
];

/// **The search's switches written `--name=value`**, and what each does
/// with the value: a value it does not take is said, and the run ends with 2.
type SetFrom = fn(&mut Grep, &str) -> Result<(), ExitCode>;
const VALUED_SWITCHES: [(&str, SetFrom); 4] = [
    ("--glob", |g, value| {
        g.include = value.to_string();
        Ok(())
    }),
    ("--exclude", |g, value| {
        g.exclude = value.to_string();
        Ok(())
    }),
    ("--chinese", |g, value| {
        g.chinese = match value {
            "off" => (false, false),
            "glyphs" => (true, false),
            "pinyin" => (false, true),
            "both" => (true, true),
            other => {
                eprintln!("yumete: --chinese: no such setting {other:?}");
                eprintln!("try off, glyphs, pinyin or both");
                return Err(ExitCode::from(2));
            }
        };
        Ok(())
    }),
    ("--color", |g, value| {
        g.colour = match value {
            "always" => Some(true),
            "never" => Some(false),
            "auto" => None,
            other => {
                eprintln!("yumete: --color: no such setting {other:?}");
                eprintln!("try auto, always or never");
                return Err(ExitCode::from(2));
            }
        };
        Ok(())
    }),
];

/// **What the command line asked for**, every flag read.
#[derive(Default)]
pub(crate) struct Cli {
    pub(crate) files: Vec<String>,
    /// Where each of [`Self::files`] opens, one entry per file: the line
    /// and column a `檔:12:5` or a `+12` named (#1121), `None` for the line
    /// it was left on.
    pub(crate) places: Vec<Option<Place>>,
    pub(crate) force_preview: bool,
    pub(crate) force_layout: Option<Layout>,
    pub(crate) force_table: bool,
    /// `--timing` answers why a launch is slow without guessing: it runs the
    /// whole of a launch and prints what each part of it cost.
    pub(crate) timing: bool,
    /// Which markup the files named on this line are written in. The config's
    /// `[syntax]` says it for a project and the extension says it for a file;
    /// this says it for one run, which is what you want when the file is
    /// called `.txt` and you know what is in it.
    pub(crate) force_syntax: Option<String>,
    /// `--encoding=big5`: what the files named are written in, for files that
    /// cannot be told, as `:open ++enc=big5` says it inside.
    pub(crate) force_encoding: Option<String>,
    /// `--export FMT`: write the files named out as html, typst, epub, docx,
    /// csv, tsv or pdf and exit — the editor's own `:export`, with `typst compile` for the
    /// last. `--out` is where; one file only, then.
    pub(crate) export: Option<String>,
    pub(crate) out: Option<String>,
    /// `--shot` prints one frame — the page as it would be drawn — and exits.
    /// `:shot` needs a window, a GUI session and a person; this is the same
    /// picture for a headless machine, a bug report, or a reviewer who has to
    /// *see* the layout rather than read an assertion about it.
    pub(crate) shot: Option<(u16, u16)>,
    /// Text, or the same frame with its colours as HTML — a theme is judged on
    /// what it looks like, and a terminal is not always there to look at.
    pub(crate) shot_html: bool,
    /// …or the window's writing alone with terminal colours, for a preview
    /// pane: `fzf --preview 'ye --ansi --shot=${FZF_PREVIEW_COLUMNS}x${FZF_PREVIEW_LINES} {}'`.
    pub(crate) shot_ansi: bool,
    /// `--readonly` opens the session locked (Feature #213): a reference 碼表,
    /// somebody else's manuscript, a file you came to read. Every buffer this
    /// run opens is locked, not only the ones named here — `:open` opens them
    /// too, and a session started to read should not go writable at the second
    /// file.
    pub(crate) readonly: bool,
    /// `-`: standard input, read to its end before anything is drawn, opened
    /// as one nameless buffer (`vim -`). `--pager`: a read-only viewer of what
    /// is piped in or of the files named, which `q` leaves. See `pager.rs`.
    pub(crate) dash: bool,
    /// The line a `+12` beside `-` named: where standard input opens, as
    /// `vim +12 -` opens it.
    pub(crate) dash_line: Option<usize>,
    pub(crate) pager: bool,
    /// `--new` says no to picking up where you left off. Opening the editor to
    /// jot one thing down and getting five chapters back is the same annoyance
    /// as the reverse, in the other direction.
    pub(crate) fresh: bool,
    /// `--private`: this run neither reads nor writes where you have been —
    /// the line each file was left on, the recent lists, the session
    /// (vim's `-i NONE`). `[editor] remember = false` is the
    /// standing answer.
    pub(crate) private: bool,
    /// `-c`: reopen last time's files even though `session` is off (the default).
    pub(crate) resume: bool,
    pub(crate) tutor: bool,
    /// `--health [what]` (helix's flag): what this machine has of what the
    /// editor reaches for, printed, and the editor never opens. The word
    /// after it lands among the files and is read from there.
    pub(crate) health: bool,
    /// Keys to press before the picture is taken. A panel that only opens after
    /// three keystrokes — the `:` menu, `::`, which-key, the候選 list — could
    /// not be looked at without a terminal and a pair of hands, and a picture
    /// of every front-end change catches what no assertion does.
    pub(crate) keys: Option<String>,
    /// **The language the editor says things in, for one run** (#494). The
    /// config's `[editor] language` is the standing answer; this is the flag,
    /// because 「打開編輯器，然後去找哪個設定能改語言」 is exactly the loop a
    /// reader who cannot read the current language is stuck in.
    pub(crate) force_language: Option<yumete_core::messages::Language>,
    /// **管道那一邊**。`ye --grep 霜` 把
    /// `檔:行:列:文字` 印到 stdout 就退出——找到回 0，一處都沒有回 1，所以
    /// `if ye --grep …` 在腳本裏是一句話。
    pub(crate) grep: Option<String>,
    /// `ye --files jia` 列出名字配得上的檔——走檔是 fd 那一半，配名字是 fzf 那一半，
    /// 而它也認拼音。
    pub(crate) listing: Option<String>,
    /// `--import helix`, `lazyvim`, `vim` or `nvim`: another editor's config
    /// turned into ours, opened unsaved for `:w`. See `import.rs`.
    pub(crate) import: Option<String>,
    /// `--import-word`: the Word files and folders named, each a `.md` beside
    /// it or under `--out`, then exit. See `yumete_core::word`.
    pub(crate) import_word: bool,
    pub(crate) overwrite: bool,
    pub(crate) original: bool,
    pub(crate) g: Grep,
    /// **這幾個開關只有配上 `--grep`/`--files` 纔有意義。** 單獨給是打錯了，不是
    /// 「沒關係」——`ye --hidden` 不許悄悄開起編輯器。
    pub(crate) modifiers: Vec<&'static str>,
}

impl Cli {
    /// Where the value of one of [`VALUE_FLAGS`] goes.
    fn value_of(&mut self, flag: &str) -> &mut Option<String> {
        match flag {
            "--syntax" => &mut self.force_syntax,
            "--encoding" => &mut self.force_encoding,
            "--grep" => &mut self.grep,
            "--files" => &mut self.listing,
            "--export" => &mut self.export,
            "--out" => &mut self.out,
            "--import" => &mut self.import,
            _ => unreachable!("every value flag is named here"),
        }
    }

    /// **One of the search's switches**, set, and noted as a modifier:
    /// whether `arg` was one. The pair `--heading`/`--no-heading` is noted
    /// as the one name.
    fn take_switch(&mut self, arg: &str) -> Result<bool, ExitCode> {
        let named = match SWITCHES.iter().find(|(name, _)| *name == arg) {
            Some(&(name, set)) => {
                set(&mut self.g);
                name
            }
            None => {
                let valued = VALUED_SWITCHES.iter().find_map(|&(name, set)| {
                    let value = arg.strip_prefix(name)?.strip_prefix('=')?;
                    Some((name, set, value))
                });
                let Some((name, set, value)) = valued else {
                    return Ok(false);
                };
                set(&mut self.g, value)?;
                name
            }
        };
        self.modifiers.push(match named {
            "--no-heading" => "--heading",
            name => name,
        });
        Ok(true)
    }
}

/// A line of a file and a character of that line, both counted from 1, as
/// grep and compilers print them.
pub(crate) type Place = (usize, Option<usize>);

/// **`檔:12` and `檔:12:5`, read off a file argument** (#1121), the way
/// `ye --grep`, grep and every compiler print a place.
///
/// Warning: **Only when the whole of it is not a file and the part before is**.
/// A file can be called `a.md:3`, and naming it opens it; and on Windows the
/// colon after a drive letter is not a line — `C:\稿\一.md:3` is the file
/// `C:\稿\一.md` at line 3, and it is read from the right, so the drive is
/// never mistaken for a path of its own.
pub(crate) fn file_and_place(arg: &str) -> (String, Option<Place>) {
    let is_file = |name: &str| {
        !name.is_empty() && std::path::Path::new(&yumete_config::expand_tilde(name)).is_file()
    };
    if std::path::Path::new(&yumete_config::expand_tilde(arg)).exists() {
        return (arg.to_string(), None);
    }
    fn number(text: &str) -> Option<(&str, usize)> {
        let (rest, digits) = text.rsplit_once(':')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((rest, digits.parse().ok()?))
    }
    if let Some((rest, last)) = number(arg) {
        if let Some((path, line)) = number(rest).filter(|(path, _)| is_file(path)) {
            return (path.to_string(), Some((line, Some(last))));
        }
        if is_file(rest) {
            return (rest.to_string(), Some((last, None)));
        }
    }
    (arg.to_string(), None)
}

/// **Read the command line** (without the program's own name).
pub(crate) fn parse_args(args: &[String]) -> Result<Cli, ExitCode> {
    let mut cli = Cli::default();
    // **vim's `+12`** (#1121): the line the next file named opens at, or the
    // last one named before it, as `ye 稿.md +12` is written too. A bare `+`
    // is the last line, as in vim.
    let mut line_for_next: Option<(String, usize)> = None;
    // **還欠着一個值的那個旗標**。
    //
    // Warning: **值收不到要當場死**。只在下一輪循環裏看一眼的閂，走完就沒人問了：
    // `ye --grep` 會悄悄落空，退出碼 0，而且**開起了編輯器**。這一格記着「誰在
    // 等」，循環走完還在等就是
    // 使用者少打了一個詞。
    let mut owed: Option<&'static str> = None;
    // **`-u` 是一把梯子，不是一個勾**（照 rg 原樣）。數的是它一共出
    // 現幾次，所以 `-u -u` 和 `-uu` 是同一句話，同 rg。一級＝連被忽略的一起搜，
    // 二級＝再加上點文件。rg 還有三級（連二進制一起搜），我們沒有那一檔。
    let mut unrestricted = 0usize;

    for arg in args.iter().cloned() {
        if let Some(which) = owed.take() {
            // Warning: **值不許長得像旗標。** 否則 `ye --grep --hidden alpha` 會把
            // `--hidden` 當成要找的詞，再把 `alpha` 當成目錄——然後說
            // 「alpha 不是一個目錄」。少打一個詞的人看不懂那句話。
            if arg.starts_with('-') && arg != "-" {
                // Warning: **先說真正的毛病。** `ye --files --heading` 的問題不是少打
                // 了一個詞——`--heading` 給 `--files` 用本來就不成立，補上一個詞
                // 之後它還會再撞一次（底下 `FOR_GREP_ONLY` 那一關）。少打一個詞
                // 是 `ye --grep --hidden alpha` 那一種，那裏這句話是對的。
                if which == "--files" && FOR_GREP_ONLY.contains(&arg.as_str()) {
                    eprintln!("yumete: {arg} shapes a pattern, and --files matches names by feel");
                    eprintln!("it belongs to --grep");
                    return Err(ExitCode::from(2));
                }
                eprintln!("yumete: {which} wants a word, not another option ({arg:?})");
                eprintln!("try 'yumete --help'");
                return Err(ExitCode::from(2));
            }
            *cli.value_of(which) = Some(arg);
            continue;
        }
        // **管道那一邊。** 開關的名字照 rg，因為那是肌肉記憶所在。
        if let Some(&flag) = VALUE_FLAGS.iter().find(|&&flag| flag == arg) {
            owed = Some(flag);
            continue;
        }
        if let Some((flag, value)) = VALUE_FLAGS
            .iter()
            .find_map(|&flag| Some((flag, arg.strip_prefix(flag)?.strip_prefix('=')?)))
        {
            *cli.value_of(flag) = Some(value.to_string());
            continue;
        }
        if cli.take_switch(&arg)? {
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return Err(ExitCode::SUCCESS);
            }
            "-V" | "--version" => {
                println!("yumete {VERSION}");
                return Err(ExitCode::SUCCESS);
            }
            // **The site's generated tables**: `ye --docgen=<dir>`.
            s if s.starts_with("--docgen=") => {
                let dir = &s["--docgen=".len()..];
                return Err(match docgen::write(std::path::Path::new(dir)) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("yumete: --docgen: {err}");
                        ExitCode::FAILURE
                    }
                });
            }
            // **These long options have no short names.** A short name follows
            // vim and helix, not rg, and they are added one at a time. `-G`
            // (`--grep`) and `-O` (`--open`) string together (see the branch
            // below), and `-h` and `-V` are every command line's.
            "--preview" => cli.force_preview = true,
            "--table" => cli.force_table = true,
            "--pager" => cli.pager = true,
            "--new" => cli.fresh = true,
            "--private" => cli.private = true,
            // **`-r` 是 `--resume` 的短名**，好讓 `ye -r` 一下就接着上次做。
            //
            // Warning: **它排在那一簇串得起來的短名前面**，否則 `-r` 長度大於一，會被
            // 讀成「第一個字母帶值、後面貼着要找的詞」。
            //
            // 選它而不選 `-R`（按下面那一簇的規矩，入口該用大寫）是因為 `-R`
            // 讀起來是 `--readonly`（vim 的 `-R` 正是只讀）：讓它當「接着做」是把
            // 一個「只讀」默默變成「可寫」，而 `-r` 在這個倉裏沒有別的意思。
            //
            // rg's `-r` is `--replace`, which is no reason against it: short
            // names follow vim and helix, not rg.
            "-r" | "--resume" => cli.resume = true,
            // **`-R` is `--readonly`**, vim's letter for it (`vim -R file`,
            // `vim -R -`). It stands alone, as `-r` does, ahead of the bundle
            // below; inside a bundle it is refused there, by name.
            "-R" | "--readonly" => cli.readonly = true,
            "--import-word" => cli.import_word = true,
            "--overwrite" => cli.overwrite = true,
            "--original" => cli.original = true,
            // **`-t` is already the table**, so this one is long only. Worth a
            // flag at all because the lesson is what a first run wants, and
            // 「open the editor, then find out how to ask for the lesson」 is
            // the loop it exists to break.
            "--tutor" => cli.tutor = true,
            "--health" => cli.health = true,
            "--timing" => cli.timing = true,
            "--shot" => cli.shot = Some((100, 30)),
            s if s.starts_with("--shot=") => match parse_size(&s["--shot=".len()..]) {
                Ok(size) => cli.shot = Some(size),
                Err(why) => {
                    eprintln!("yumete: {why}");
                    eprintln!("try 'yumete --help'");
                    return Err(ExitCode::from(2));
                }
            },
            "--html" => cli.shot_html = true,
            "--ansi" => cli.shot_ansi = true,
            s if s.starts_with("--keys=") => cli.keys = Some(s["--keys=".len()..].to_string()),
            s if s.starts_with("--lang=") => {
                let want = &s["--lang=".len()..];
                match yumete_core::messages::Language::parse(want) {
                    Some(language) => cli.force_language = Some(language),
                    None => {
                        eprintln!("yumete: --lang: no language called {want:?}");
                        eprintln!("try zht (繁體), zhs (简体) or en");
                        return Err(ExitCode::from(2));
                    }
                }
            }
            "--vertical" => cli.force_layout = Some(Layout::Vertical),
            "--horizontal" => cli.force_layout = Some(Layout::Horizontal),
            // Warning: **「要一個值」和「不認得」是兩句話**。`ye --grep 霜 --chinese off`
            // 不許答「unknown option '--chinese'」——那個旗標認得，不認得的是這個
            // 寫法，而 `--chinese off` 是很自然的一種寫法。
            "--chinese" | "--glob" | "--exclude" | "--color" | "--lang" | "--keys" => {
                eprintln!("yumete: {arg} is written with an equals sign, as in {arg}=…");
                eprintln!("try 'yumete --help'");
                return Err(ExitCode::from(2));
            }
            // 這七個短名只有長名——說出它的長名，別只說「不認得」。
            "-t" | "-v" | "-c" | "-n" | "-p" | "-s" | "-H" => {
                let long = match arg.as_str() {
                    "-t" => "--table",
                    "-v" => "--vertical",
                    "-c" => "--resume",
                    "-n" => "--new",
                    "-p" => "--preview",
                    "-s" => "--syntax",
                    _ => "--horizontal",
                };
                eprintln!("yumete: '{arg}' is gone; it is spelt '{long}' now");
                return Err(ExitCode::from(2));
            }
            // **短名串得起來，帶值的那個把值留給下一個詞**。
            //
            // `-G zhongguo` 找詞、`-GO zhongguo` 找完直接開編輯器。能這麼串，靠的
            // 正是那條「參數必須空一格」：getopt 的規矩裏值可以貼在字母後面，於
            // 是 `-GO x` 只能讀成「`-G`，值是 `O`」；**貼寫這條路一堵死，`O` 就
            // 只可能是另一個字母**，`-GO` 再沒有第二種讀法。代價兩個，都在下面
            // 當場報錯：貼着寫（`-Gzhongguo`），以及一串裏兩個帶值的。
            //
            // **The two entry letters are upper case.** They are not switches:
            // they decide which question the whole program asks, and the
            // capital shows it. `--files` has no letter.
            s if s.len() > 1 && s.starts_with('-') && !s.starts_with("--") => {
                let letters: Vec<char> = s[1..].chars().collect();
                let mut wants: Option<&'static str> = None;
                for (i, c) in letters.iter().enumerate() {
                    let long = match c {
                        'G' => "--grep",
                        'O' => "--open",
                        // 兩個不帶值的開關，字母與語意都照 rg：`-u` 那把梯子，
                        // 和 `-.`（rg 用一個點，不是字母）。
                        'u' => {
                            unrestricted += 1;
                            continue;
                        }
                        '.' => {
                            cli.take_switch("--hidden")?;
                            continue;
                        }
                        _ => {
                            // **第一個字母帶值、後面卻不是認得的字母**——那多半不是
                            // 「不認得的開關」，而是把要找的詞貼在了後面。說清楚是
                            // 哪一件事，別讓人對着 `unknown option '-z'` 發愣。
                            // `-R` and `-r` say how the editor opens; the
                            // bundle is the search's letters. A bundle made only
                            // of known letters (`-GOR`) is that mistake; one with
                            // other letters after `G` (`-Gread`) is a glued word.
                            let only_flags = letters.iter().all(|l| "GOu.Rr".contains(*l));
                            if matches!(c, 'R' | 'r') && only_flags {
                                eprintln!(
                                    "yumete: '-{c}' stands alone, not in a bundle like '{s}'"
                                );
                                eprintln!("try 'yumete --help'");
                            } else if i > 0 && letters[0] == 'G' {
                                let word = &s[2..];
                                eprintln!(
                                    "yumete: -G wants its word in the next argument: -G {word}"
                                );
                            } else if matches!(c, 'R' | 'r') {
                                eprintln!(
                                    "yumete: '-{c}' stands alone, not in a bundle like '{s}'"
                                );
                                eprintln!("try 'yumete --help'");
                            } else if matches!(c, 'g' | 'o') {
                                let up = c.to_ascii_uppercase();
                                eprintln!("yumete: '-{c}' is spelt '-{up}' here");
                            } else if *c == 'f' {
                                eprintln!("yumete: --files has no short name yet");
                                eprintln!("try 'yumete --help'");
                            } else {
                                eprintln!("yumete: unknown option '-{c}' (in '{s}')");
                                eprintln!("try 'yumete --help'");
                            }
                            return Err(ExitCode::from(2));
                        }
                    };
                    match long {
                        "--open" => {
                            cli.take_switch("--open")?;
                        }
                        _ => match wants {
                            Some(already) if already == long => {}
                            Some(already) => {
                                eprintln!(
                                    "yumete: {already} and {long} each want a word; one to a bundle"
                                );
                                eprintln!("try 'yumete --help'");
                                return Err(ExitCode::from(2));
                            }
                            None => wants = Some(long),
                        },
                    }
                }
                if let Some(long) = wants {
                    owed = Some(long);
                }
            }
            // **A lone `-` is standard input**, as it is to vim; a file truly
            // named `-` is `./-`.
            "-" => {
                cli.dash = true;
                if let Some((_, line)) = line_for_next.take() {
                    cli.dash_line = Some(line);
                }
            }
            s if s.starts_with('-') => {
                eprintln!("yumete: unknown option '{s}'");
                eprintln!("try 'yumete --help'");
                return Err(ExitCode::from(2));
            }
            s if s.starts_with('+') && s[1..].bytes().all(|b| b.is_ascii_digit()) => {
                let line = match &s[1..] {
                    "" => usize::MAX,
                    digits => digits.parse().unwrap_or(usize::MAX),
                };
                line_for_next = Some((s.to_string(), line));
            }
            s => {
                let (file, place) = file_and_place(s);
                let place = match line_for_next.take() {
                    Some((_, line)) => Some((line, None)),
                    None => place,
                };
                cli.files.push(file);
                cli.places.push(place);
            }
        }
    }
    if let Some((written, line)) = line_for_next {
        match cli.places.last_mut() {
            Some(place) => *place = Some((line, None)),
            // `ye - +12`: no file named, so the line is standard input's.
            None if cli.dash => cli.dash_line = Some(line),
            None => {
                eprintln!("yumete: {written} is a line in a file, and no file is named");
                eprintln!("try 'yumete --help'");
                return Err(ExitCode::from(2));
            }
        }
    }

    // **`-u` 那把梯子只有兩級。** 第三級在 rg 是「連二進制一起搜」，而我們根本不讀
    // 二進制檔（頭一千零二十四個字節裏有 NUL 就當它不是散文）——說清楚有幾級，
    // 比把 `-uuu` 當成 `-uu` 悄悄收下好。
    match unrestricted {
        0 => {}
        1 => {
            cli.take_switch("--no-ignore")?;
        }
        2 => {
            cli.g.hidden = true;
            cli.take_switch("--no-ignore")?;
        }
        many => {
            eprintln!("yumete: -u has two levels, not {many}");
            eprintln!("-u searches what .gitignore names; -uu adds the dot-files");
            return Err(ExitCode::from(2));
        }
    }

    // **參數層的四道閘**，四條都真按得出來。
    if let Some(which) = owed {
        eprintln!("yumete: {which} wants a word after it");
        eprintln!("try 'yumete --help'");
        return Err(ExitCode::from(2));
    }
    Ok(cli)
}
