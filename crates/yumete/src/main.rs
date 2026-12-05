//! `yumete` — the binary entry point.
//!
//! yumete parses command-line arguments, opens the given file(s) into the
//! editor (or starts a new scratch buffer when none are given), and launches the
//! interactive terminal editor. When standard output is not a terminal, or with
//! `--preview`, it instead prints a non-interactive preview of the active
//! buffer (useful for piping and for quick inspection).

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

use yumete_config::Layout;
use yumete_core::input::Key;
use yumete_core::search_panel::{Case, Where};
use yumete_core::{Editor, TextStore};
use yumete_ime::{CommitStrategy, ImeSession, Scheme};

/// What this binary is, exactly — stamped by `build.rs` at compile time.
///
/// `0.1.0-dev.20260905123000+bbc1485.dirty`: the version, when it was built,
/// the commit it was built from, and whether that commit was the whole truth.
/// A release build (`YUMETE_RELEASE=1`) is the bare `0.1.0`.
const VERSION: &str = env!("YUMETE_VERSION");

/// Warning: **`--files` 只認得走檔那幾個。** 別的是給式子用的，而檔名那一邊用的是
/// 挑選器的模糊匹配，根本沒有式子。給了就要說，不許**悄悄不生效**：`--help` 說
/// 「下面每一個都還管用」，說了假話比少一個功能壞。
///
/// 讀兩處：`--files` 還欠着詞的時候（那一句話要說對原因），與參數讀完之後。
const FOR_GREP_ONLY: [&str; 8] = [
    "--ignore-case",
    "--case-sensitive",
    "--word",
    "--regex",
    "--fixed",
    "--fuzzy",
    "--chinese",
    "--heading",
];

/// **這台機器以前用過 yumete 沒有。**
///
/// Warning: **要在任何人碰數據目錄之前問**，所以它在 `main` 的第一行。那個目錄一啓動
/// 就會被建出來（草稿、會話都在裏面），問晚一步答案就永遠是「用過」。
fn first_time_ever() -> bool {
    !yumete_config::data_dir().exists()
}

/// **這台機器上有 vim 的痕跡嗎。**
///
/// 只看兩個最常見的地方。看不見不代表沒有（有人把配置放在別處），所以這一支答
/// 「不」的代價只是少說一句話，不會把誰的鍵位弄錯。
fn looks_like_a_vim_reader() -> bool {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return false;
    };
    home.join(".vimrc").exists()
        || home.join(".vim").join("vimrc").exists()
        || home.join(".config").join("nvim").exists()
}

/// **第一次打開、而且看見 vim 的痕跡時，把鍵位寫下來。**
///
/// Warning: **這是 yumete 第一次寫配置文件**（在這之前全樹沒有一處創建它）。寫下來
/// 而不是每次重新偵測，是為了**往後不再看別人家的文件**：哪天 `.vimrc` 被刪了，
/// 鍵位也不該跟着無聲無息地變回去。
fn write_the_first_config() {
    let dir = yumete_config::config_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("config.toml");
    // 已經有一份就不碰——偵測只在「第一次」跑，可這一句是給意外留的門。
    if path.exists() {
        return;
    }
    let _ = std::fs::write(&path, import::FIRST_CONFIG);
}

/// **Start again in `there`** — the other half of `空格 o p`.
///
/// Only ever returns on failure: on success this process either *is* the new
/// one or has already waited for it and exited.
///
/// Warning: **`exec` is Unix-only**, so it stays behind a `cfg`: none of the
/// local gates is a Windows build, and only CI sees a tree that does not
/// compile there. Windows has no call that replaces the running image, so there the
/// editor starts as a child and this process waits for it and leaves with its
/// status: one extra process in the table, and the same thing seen from the
/// shell that typed it.
fn reopen_in(there: &std::path::Path) -> std::io::Result<()> {
    std::env::set_current_dir(there)?;
    let me = std::env::current_exe()?;
    // `--resume` rather than nothing: the point of going there is the work
    // that was left there, and `[editor] session` may well be off.
    let mut born = std::process::Command::new(me);
    born.arg("--resume");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(born.exec())
    }
    #[cfg(not(unix))]
    {
        let code = born.spawn()?.wait()?.code().unwrap_or(0);
        std::process::exit(code)
    }
}

mod docgen;
mod health;
mod import;
mod md_render;
mod pager;

fn main() -> ExitCode {
    // **The font 漢字 in a TeX formula are set in**: RaTeX reads
    // it from the environment, which may only be changed while this is the
    // one thread — so first, before anything starts another.
    yumete_tui::tex::choose_cjk_font();
    // **The rendered Markdown preview, without the editor**: a
    // developer's door, not in `--help`.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--md-render") {
        return md_render::run(&args[2..]);
    }
    // **The tables this binary carries**: handed to the IME
    // before anything asks it for a scheme, so the scan and every load see
    // them behind whatever is installed.
    yumete_ime::carry(yumete_ime::Carried {
        file: yumete_tables::file,
        has: yumete_tables::has,
        names: || yumete_tables::names().collect(),
        version: yumete_tables::VERSION,
    });
    // **第一次打開就問一次**，在任何東西碰數據目錄之前（見 `first_time_ever`）。
    let brand_new = first_time_ever();
    let mut files: Vec<String> = Vec::new();
    let mut force_preview = false;
    let mut force_layout: Option<Layout> = None;
    let mut force_table = false;
    // `--timing` answers why a launch is slow without guessing: it runs the
    // whole of a launch and prints what each part of it cost.
    let mut timing = false;
    // Which markup the files named on this line are written in. The config's
    // `[syntax]` says it for a project and the extension says it for a file;
    // this says it for one run, which is what you want when the file is
    // called `.txt` and you know what is in it.
    let mut force_syntax: Option<String> = None;
    // `--encoding=big5`: what the files named are written in, for files that
    // cannot be told, as `:open ++enc=big5` says it inside.
    let mut force_encoding: Option<String> = None;
    // `--export FMT`: write the files named out as html, typst, epub, docx,
    // csv, tsv or pdf and exit — the editor's own `:export`, with `typst compile` for the
    // last. `--out` is where; one file only, then.
    let mut export: Option<String> = None;
    let mut out: Option<String> = None;
    // `--shot` prints one frame — the page as it would be drawn — and exits.
    // `:shot` needs a window, a GUI session and a person; this is the same
    // picture for a headless machine, a bug report, or a reviewer who has to
    // *see* the layout rather than read an assertion about it.
    let mut shot: Option<(u16, u16)> = None;
    // Text, or the same frame with its colours as HTML — a theme is judged on
    // what it looks like, and a terminal is not always there to look at.
    let mut shot_html = false;
    // …or the window's writing alone with terminal colours, for a preview
    // pane: `fzf --preview 'ye --ansi --shot=${FZF_PREVIEW_COLUMNS}x${FZF_PREVIEW_LINES} {}'`.
    let mut shot_ansi = false;
    // `--readonly` opens the session locked (Feature #213): a reference 碼表,
    // somebody else's manuscript, a file you came to read. Every buffer this
    // run opens is locked, not only the ones named here — `:open` opens them
    // too, and a session started to read should not go writable at the second
    // file.
    let mut readonly = false;
    // `-`: standard input, read to its end before anything is drawn, opened
    // as one nameless buffer (`vim -`). `--pager`: a read-only viewer of what
    // is piped in or of the files named, which `q` leaves. See `pager.rs`.
    let mut dash = false;
    let mut pager = false;
    // `--new` says no to picking up where you left off. Opening the editor to
    // jot one thing down and getting five chapters back is the same annoyance
    // as the reverse, in the other direction.
    let mut fresh = false;
    // `--private`: this run neither reads nor writes where you have been —
    // the line each file was left on, the recent lists, the session
    // (vim's `-i NONE`). `[editor] remember = false` is the
    // standing answer.
    let mut private = false;
    // `-c`: reopen last time's files even though `session` is off (the default).
    let mut resume = false;
    let mut tutor = false;
    // `--health [what]` (helix's flag): what this machine has of what the
    // editor reaches for, printed, and the editor never opens. The word
    // after it lands among the files and is read from there.
    let mut health = false;
    // Keys to press before the picture is taken. A panel that only opens after
    // three keystrokes — the `:` menu, `::`, which-key, the候選 list — could
    // not be looked at without a terminal and a pair of hands, and a picture
    // of every front-end change catches what no assertion does.
    let mut keys: Option<String> = None;
    // **The language the editor says things in, for one run** (#494). The
    // config's `[editor] language` is the standing answer; this is the flag,
    // because 「打開編輯器，然後去找哪個設定能改語言」 is exactly the loop a
    // reader who cannot read the current language is stuck in.
    let mut force_language: Option<yumete_core::messages::Language> = None;
    // **管道那一邊**。`ye --grep 霜` 把
    // `檔:行:列:文字` 印到 stdout 就退出——找到回 0，一處都沒有回 1，所以
    // `if ye --grep …` 在腳本裏是一句話。
    let mut grep: Option<String> = None;
    // `ye --files jia` 列出名字配得上的檔——走檔是 fd 那一半，配名字是 fzf 那一半，
    // 而它也認拼音。
    let mut listing: Option<String> = None;
    // `--import helix`, `lazyvim`, `vim` or `nvim`: another editor's config
    // turned into ours, opened unsaved for `:w`. See `import.rs`.
    let mut import: Option<String> = None;
    // `--import-word`: the Word files and folders named, each a `.md` beside
    // it or under `--out`, then exit. See `yumete_core::word`.
    let mut import_word = false;
    let mut overwrite = false;
    let mut original = false;
    let mut g = Grep::default();
    // **還欠着一個值的那個旗標**。
    //
    // Warning: **值收不到要當場死**。只在下一輪循環裏看一眼的閂，走完就沒人問了：
    // `ye --grep` 會悄悄落空，退出碼 0，而且**開起了編輯器**。這一格記着「誰在
    // 等」，循環走完還在等就是
    // 使用者少打了一個詞。
    let mut owed: Option<&'static str> = None;
    // **這幾個開關只有配上 `--grep`/`--files` 纔有意義。** 單獨給是打錯了，不是
    // 「沒關係」——`ye --hidden` 不許悄悄開起編輯器。
    let mut modifiers: Vec<&'static str> = Vec::new();
    // **`-u` 是一把梯子，不是一個勾**（照 rg 原樣）。數的是它一共出
    // 現幾次，所以 `-u -u` 和 `-uu` 是同一句話，同 rg。一級＝連被忽略的一起搜，
    // 二級＝再加上點文件。rg 還有三級（連二進制一起搜），我們沒有那一檔。
    let mut unrestricted = 0usize;

    for arg in std::env::args().skip(1) {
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
                    return ExitCode::from(2);
                }
                eprintln!("yumete: {which} wants a word, not another option ({arg:?})");
                eprintln!("try 'yumete --help'");
                return ExitCode::from(2);
            }
            match which {
                "--syntax" => force_syntax = Some(arg),
                "--encoding" => force_encoding = Some(arg),
                "--grep" => grep = Some(arg),
                "--files" => listing = Some(arg),
                "--export" => export = Some(arg),
                "--out" => out = Some(arg),
                "--import" => import = Some(arg),
                _ => unreachable!("every owed flag is named here"),
            }
            continue;
        }
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("yumete {VERSION}");
                return ExitCode::SUCCESS;
            }
            // **The site's generated tables**: `ye --docgen=<dir>`.
            s if s.starts_with("--docgen=") => {
                let dir = &s["--docgen=".len()..];
                return match docgen::write(std::path::Path::new(dir)) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("yumete: --docgen: {err}");
                        ExitCode::FAILURE
                    }
                };
            }
            // **These long options have no short names.** A short name follows
            // vim and helix, not rg, and they are added one at a time. `-G`
            // (`--grep`) and `-O` (`--open`) string together (see the branch
            // below), and `-h` and `-V` are every command line's.
            "--preview" => force_preview = true,
            "--table" => force_table = true,
            "--pager" => pager = true,
            "--new" => fresh = true,
            "--private" => private = true,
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
            "-r" | "--resume" => resume = true,
            // **`-R` is `--readonly`**, vim's letter for it (`vim -R file`,
            // `vim -R -`). It stands alone, as `-r` does, ahead of the bundle
            // below; inside a bundle it is refused there, by name.
            "-R" | "--readonly" => readonly = true,
            // **管道那一邊。** 開關的名字照 rg，因為那是肌肉記憶所在。
            "--grep" => owed = Some("--grep"),
            s if s.starts_with("--grep=") => grep = Some(s["--grep=".len()..].to_string()),
            "--export" => owed = Some("--export"),
            s if s.starts_with("--export=") => export = Some(s["--export=".len()..].to_string()),
            "--out" => owed = Some("--out"),
            s if s.starts_with("--out=") => out = Some(s["--out=".len()..].to_string()),
            "--import" => owed = Some("--import"),
            s if s.starts_with("--import=") => import = Some(s["--import=".len()..].to_string()),
            "--import-word" => import_word = true,
            "--overwrite" => overwrite = true,
            "--original" => original = true,
            "--files" => owed = Some("--files"),
            s if s.starts_with("--files=") => listing = Some(s["--files=".len()..].to_string()),
            "--ignore-case" => {
                g.case = Some(Case::Insensitive);
                modifiers.push("--ignore-case");
            }
            "--case-sensitive" => {
                g.case = Some(Case::Sensitive);
                modifiers.push("--case-sensitive");
            }
            "--word" => {
                g.word = true;
                modifiers.push("--word");
            }
            "--regex" => {
                g.regex = true;
                modifiers.push("--regex");
            }
            "--fixed" => {
                g.regex = false;
                modifiers.push("--fixed");
            }
            "--fuzzy" => {
                g.fuzzy = true;
                modifiers.push("--fuzzy");
            }
            // **兩件事，兩個開關**，字母與語意都同 rg：想搜 `.gitignore` 裏那幾個
            // 目錄的人，不必去撥一個名叫 `--hidden` 的旗標。
            "--hidden" => {
                g.hidden = true;
                modifiers.push("--hidden");
            }
            "--no-ignore" => {
                g.ignored = true;
                modifiers.push("--no-ignore");
            }
            s if s.starts_with("--glob=") => {
                g.include = s["--glob=".len()..].to_string();
                modifiers.push("--glob");
            }
            s if s.starts_with("--exclude=") => {
                g.exclude = s["--exclude=".len()..].to_string();
                modifiers.push("--exclude");
            }
            s if s.starts_with("--chinese=") => match s["--chinese=".len()..].as_ref() {
                "off" => {
                    g.chinese = (false, false);
                    modifiers.push("--chinese");
                }
                "glyphs" => {
                    g.chinese = (true, false);
                    modifiers.push("--chinese");
                }
                "pinyin" => {
                    g.chinese = (false, true);
                    modifiers.push("--chinese");
                }
                "both" => {
                    g.chinese = (true, true);
                    modifiers.push("--chinese");
                }
                other => {
                    eprintln!("yumete: --chinese: no such setting {other:?}");
                    eprintln!("try off, glyphs, pinyin or both");
                    return ExitCode::from(2);
                }
            },
            // **缺省搜當前目錄**，和 rg 一樣；這一個往上搜到項目的根。
            "--project" => {
                g.project = true;
                modifiers.push("--project");
            }
            "--open" => {
                g.open = true;
                modifiers.push("--open");
            }
            "--heading" => {
                g.heading = Some(true);
                modifiers.push("--heading");
            }
            "--no-heading" => {
                g.heading = Some(false);
                modifiers.push("--heading");
            }
            s if s.starts_with("--color=") => match s["--color=".len()..].as_ref() {
                "always" => {
                    g.colour = Some(true);
                    modifiers.push("--color");
                }
                "never" => {
                    g.colour = Some(false);
                    modifiers.push("--color");
                }
                "auto" => {
                    g.colour = None;
                    modifiers.push("--color");
                }
                other => {
                    eprintln!("yumete: --color: no such setting {other:?}");
                    eprintln!("try auto, always or never");
                    return ExitCode::from(2);
                }
            },
            // **`-t` is already the table**, so this one is long only. Worth a
            // flag at all because the lesson is what a first run wants, and
            // 「open the editor, then find out how to ask for the lesson」 is
            // the loop it exists to break.
            "--tutor" => tutor = true,
            "--health" => health = true,
            "--timing" => timing = true,
            "--shot" => shot = Some((100, 30)),
            s if s.starts_with("--shot=") => match parse_size(&s["--shot=".len()..]) {
                Ok(size) => shot = Some(size),
                Err(why) => {
                    eprintln!("yumete: {why}");
                    eprintln!("try 'yumete --help'");
                    return ExitCode::from(2);
                }
            },
            "--html" => shot_html = true,
            "--ansi" => shot_ansi = true,
            s if s.starts_with("--keys=") => keys = Some(s["--keys=".len()..].to_string()),
            "--syntax" => owed = Some("--syntax"),
            "--encoding" => owed = Some("--encoding"),
            s if s.starts_with("--encoding=") => {
                force_encoding = Some(s["--encoding=".len()..].to_string())
            }
            s if s.starts_with("--syntax=") => {
                force_syntax = Some(s["--syntax=".len()..].to_string())
            }
            s if s.starts_with("--lang=") => {
                let want = &s["--lang=".len()..];
                match yumete_core::messages::Language::parse(want) {
                    Some(language) => force_language = Some(language),
                    None => {
                        eprintln!("yumete: --lang: no language called {want:?}");
                        eprintln!("try zht (繁體), zhs (简体) or en");
                        return ExitCode::from(2);
                    }
                }
            }
            "--vertical" => force_layout = Some(Layout::Vertical),
            "--horizontal" => force_layout = Some(Layout::Horizontal),
            // Warning: **「要一個值」和「不認得」是兩句話**。`ye --grep 霜 --chinese off`
            // 不許答「unknown option '--chinese'」——那個旗標認得，不認得的是這個
            // 寫法，而 `--chinese off` 是很自然的一種寫法。
            "--chinese" | "--glob" | "--exclude" | "--color" | "--lang" | "--keys" => {
                eprintln!("yumete: {arg} is written with an equals sign, as in {arg}=…");
                eprintln!("try 'yumete --help'");
                return ExitCode::from(2);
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
                return ExitCode::from(2);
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
                            g.hidden = true;
                            modifiers.push("--hidden");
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
                                eprintln!("yumete: '-{c}' stands alone, not in a bundle like '{s}'");
                                eprintln!("try 'yumete --help'");
                            } else if i > 0 && letters[0] == 'G' {
                                let word = &s[2..];
                                eprintln!(
                                    "yumete: -G wants its word in the next argument: -G {word}"
                                );
                            } else if matches!(c, 'R' | 'r') {
                                eprintln!("yumete: '-{c}' stands alone, not in a bundle like '{s}'");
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
                            return ExitCode::from(2);
                        }
                    };
                    match long {
                        "--open" => {
                            g.open = true;
                            modifiers.push("--open");
                        }
                        _ => match wants {
                            Some(already) if already == long => {}
                            Some(already) => {
                                eprintln!(
                                    "yumete: {already} and {long} each want a word; one to a bundle"
                                );
                                eprintln!("try 'yumete --help'");
                                return ExitCode::from(2);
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
            "-" => dash = true,
            s if s.starts_with('-') => {
                eprintln!("yumete: unknown option '{s}'");
                eprintln!("try 'yumete --help'");
                return ExitCode::from(2);
            }
            s => files.push(s.to_string()),
        }
    }

    // **`-u` 那把梯子只有兩級。** 第三級在 rg 是「連二進制一起搜」，而我們根本不讀
    // 二進制檔（頭一千零二十四個字節裏有 NUL 就當它不是散文）——說清楚有幾級，
    // 比把 `-uuu` 當成 `-uu` 悄悄收下好。
    match unrestricted {
        0 => {}
        1 => {
            g.ignored = true;
            modifiers.push("--no-ignore");
        }
        2 => {
            g.ignored = true;
            g.hidden = true;
            modifiers.push("--no-ignore");
        }
        many => {
            eprintln!("yumete: -u has two levels, not {many}");
            eprintln!("-u searches what .gitignore names; -uu adds the dot-files");
            return ExitCode::from(2);
        }
    }

    // **參數層的四道閘**，四條都真按得出來。
    if let Some(which) = owed {
        eprintln!("yumete: {which} wants a word after it");
        eprintln!("try 'yumete --help'");
        return ExitCode::from(2);
    }
    // **`-` and `--pager` open text to read**: beside a search, an export or
    // an import, one of the two would be dropped without a word.
    if dash || pager {
        let flag = if pager { "--pager" } else { "'-'" };
        if import.is_some() || import_word || grep.is_some() || listing.is_some() || export.is_some() || health {
            eprintln!("yumete: {flag} opens text to read; it takes no search, export, import or --health");
            return ExitCode::from(2);
        }
    }
    // **Standard input is read here**, to its end, before the terminal is
    // asked anything: the questions about its background and its widths are
    // answered on standard input, which then has to be the terminal again.
    let drawing_a_frame = shot.is_some() || std::io::stdout().is_terminal();
    let stdin_is_terminal = std::io::stdin().is_terminal();
    // The rest of a pager's input, still arriving.
    let mut inflow: Option<pager::Stream> = None;
    // The editor alone, on a terminal: what is piped into it is its text.
    let alone = files.is_empty()
        && shot.is_none()
        && std::io::stdout().is_terminal()
        && import.is_none()
        && !import_word
        && grep.is_none()
        && listing.is_none()
        && export.is_none()
        && !health;
    let mut piped: Option<(String, yumete_core::ink::InkLines)> = match pager::plan(dash, pager, !files.is_empty(), stdin_is_terminal, drawing_a_frame, alone) {
        pager::Plan::Editor | pager::Plan::Files => None,
        pager::Plan::Piped => {
            let bytes = match pager::read_stdin() {
                Ok(bytes) => bytes,
                Err(err) => {
                    eprintln!("yumete: standard input: {err}");
                    return ExitCode::FAILURE;
                }
            };
            pager::take_keys_from_the_terminal();
            match bytes.is_empty() {
                true => None,
                false => Some((pager::without_overstrikes(&String::from_utf8_lossy(&bytes)), Vec::new())),
            }
        }
        pager::Plan::Refuse(lines) => {
            for line in lines {
                eprintln!("{line}");
            }
            return ExitCode::from(2);
        }
        pager::Plan::PassStdin => {
            return match pager::pass_stdin() {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("yumete: standard input: {err}");
                    ExitCode::FAILURE
                }
            };
        }
        pager::Plan::PassFiles => {
            return match pager::pass_files(&files) {
                Ok(()) => ExitCode::SUCCESS,
                Err((name, err)) => {
                    eprintln!("yumete: cannot read '{name}': {err}");
                    ExitCode::FAILURE
                }
            };
        }
        // **A pager on the screen opens before its input ends**, on what has
        // come in a moment, and takes the rest as it arrives. A picture
        // (`--shot`) is of the whole input, read first, so it is the same
        // picture however fast the command is.
        pager::Plan::Stdin if pager && shot.is_none() => {
            let stream = match pager::stream_stdin() {
                Ok(stream) => stream,
                Err(err) => {
                    eprintln!("yumete: standard input: {err}");
                    return ExitCode::FAILURE;
                }
            };
            pager::take_keys_from_the_terminal();
            let start = stream.gather(std::time::Duration::from_millis(150), 256 * 1024);
            if !start.ended {
                inflow = Some(stream);
            }
            Some((start.text, start.ink))
        }
        pager::Plan::Stdin => {
            let bytes = match pager::read_stdin() {
                Ok(bytes) => bytes,
                Err(err) => {
                    eprintln!("yumete: standard input: {err}");
                    return ExitCode::FAILURE;
                }
            };
            pager::take_keys_from_the_terminal();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            Some(match pager {
                true => pager::Reader::default().read(&text),
                false => (pager::without_overstrikes(&text), Vec::new()),
            })
        }
    };
    // A pager is a look: `--readonly`'s lock, the one there is.
    if pager {
        readonly = true;
    }
    // **`--import` opens one thing**: the config it worked out, unsaved.
    // Files or a search beside it would be quietly dropped, so they are
    // refused.
    let imported = match import {
        Some(which) => {
            if !files.is_empty() || grep.is_some() || listing.is_some() || export.is_some() {
                eprintln!("yumete: --import opens the imported config and nothing else; it takes no files, search or export");
                return ExitCode::from(2);
            }
            match import::run(&which) {
                // No terminal to open it in: the config is printed, for the
                // reader to put where they want, and nothing is written.
                Ok(ready) if !std::io::stdout().is_terminal() && shot.is_none() => {
                    print!("{}", ready.text);
                    eprintln!("yumete: not a terminal, so the imported config is printed and nothing is written; run ye --import in a terminal to open it");
                    return ExitCode::SUCCESS;
                }
                Ok(ready) => Some(ready),
                Err(code) => return code,
            }
        }
        None => None,
    };
    if import_word {
        if grep.is_some() || listing.is_some() || export.is_some() {
            eprintln!("yumete: --import-word converts Word files and exits; it takes no search or export");
            return ExitCode::from(2);
        }
        return run_import_word(&files, out.as_deref(), overwrite, original);
    }
    for (given, flag) in [(overwrite, "--overwrite"), (original, "--original")] {
        if given {
            eprintln!("yumete: {flag} only means something with --import-word");
            return ExitCode::from(2);
        }
    }
    if grep.is_some() && listing.is_some() {
        eprintln!("yumete: --grep and --files ask two different questions; pick one");
        return ExitCode::from(2);
    }
    if grep.as_ref().or(listing.as_ref()).is_some_and(|p| p.trim().is_empty()) {
        // 空的詞一邊會回「什麼都沒有」、一邊會回「每一個檔」——兩種答案，都不是答案。
        eprintln!("yumete: the pattern is empty");
        return ExitCode::from(2);
    }
    if grep.is_none() && listing.is_none() {
        if let Some(stray) = modifiers.first() {
            eprintln!("yumete: {stray} only means something with --grep or --files");
            eprintln!("try 'yumete --help'");
            return ExitCode::from(2);
        }
    }
    if listing.is_some() {
        if let Some(stray) = modifiers.iter().find(|m| FOR_GREP_ONLY.contains(m)) {
            eprintln!("yumete: {stray} shapes a pattern, and --files matches names by feel");
            eprintln!("it belongs to --grep");
            return ExitCode::from(2);
        }
    }

    // **`--open` 之外纔印到 stdout 就退出。** 帶了 `--open` 的那一條往下走，等編輯
    // 器建好、配置載好、檔開好之後再把面板擺出來（底下那一處）。
    if !g.open {
        // **管道那一邊說英文**，和 rg 對齊：管道裏的工具好復用。
        //
        // 編輯器裏的話是給寫書的人看的；這裏印出來的多半是給**另一個程序**看的，
        // 或者給一個正在拼管道的人看的——那一群詞的通用語是英文。明寫了
        // `--lang` 的人照他說的來。
        yumete_core::messages::set_language(
            force_language.unwrap_or(yumete_core::messages::Language::English),
        );
        if let Some(pattern) = &grep {
            return run_grep(pattern, &files, &g);
        }
        if let Some(pattern) = &listing {
            return run_files(pattern, &files, &g);
        }
    }

    if health {
        return health::run(files.first().map(String::as_str), force_language);
    }

    let mut editor = Editor::new();
    // **Formulas in an HTML export are drawn by RaTeX**, which
    // lives in the front end: `:export html`, `ye --export html` and the
    // browser preview all go through the editor's export.
    editor.set_formula_painter(yumete_tui::tex::for_export);
    let launch = std::time::Instant::now();
    let mut marks: Vec<(&str, std::time::Duration)> = Vec::new();
    // Each mark is the time *since the launch*; the deltas are worked out
    // when they are printed, so a mark cannot drift.
    let mark = |what: &'static str, marks: &mut Vec<(&str, std::time::Duration)>| {
        marks.push((what, launch.elapsed()));
    };

    // Load global + per-project config and apply the keymap.
    //
    // Warning: **從命令行說的那個地方往上找項目配置，不從 shell 站的地方**。
    // 無條件走 `current_dir()` 的話，在 `/tmp` 敲 `ye ~/書/三體/卷一/第一章.md`，
    // 編輯器的根算出來是 `~/書/三體`，而 `.yumete/config.toml` 一個都載不到——
    // 配置與根各認各的地方。
    // Warning: **只有「給了一個文件夾」纔算**。給一個檔不動工作路徑——照 helix。
    // 見 `Editor::set_root`。
    let said_where = files.first().and_then(|first| {
        let at = std::path::PathBuf::from(yumete_config::expand_tilde(first));
        let full = match at.is_absolute() {
            true => at,
            false => std::env::current_dir().unwrap_or_default().join(at),
        };
        let here = full.is_dir().then_some(full)?;
        // Warning: **規範化**，同 `Editor::set_root`——不然 `ye ../書/一.md` 與
        // `ye /repo/書/一.md` 指同一個項目，卻哈希出兩份會話。
        Some(std::fs::canonicalize(&here).unwrap_or(here))
    });
    // 遞進去的是**項目根**，不是工作路徑——同 helix 的
    // `find_workspace().0.join(".helix")`。
    let config_root = said_where
        .clone()
        .or_else(|| std::env::current_dir().ok())
        .map(|from| yumete_core::editor::book_root_of(&from));
    let (mut config, config_problems) = match &config_root {
        Some(root) => yumete_config::Config::load_reporting_from(root),
        None => yumete_config::Config::load_reporting(),
    };
    // Where the reader says the 宇浩 data is, before anything asks. Set once
    // here rather than passed down, because the places that build an IME
    // session are several and none of them carries a config.
    if !config.ime.data_dirs.is_empty() {
        yumete_config::set_data_dirs(config.ime.data_dirs.clone());
    }
    // Settled before anything is measured: every width question downstream —
    // wrap, gutter, cursor, the 縱 grid — asks the same global.
    //
    // `auto` asks the terminal, because the terminal is the only thing that
    // knows what its font does with `—` and `…`, and a writer cannot be
    // expected to diagnose a caret two cells off the character as a setting.
    // A terminal that will not answer is taken to draw them narrow: that is
    // what the page itself does, so at least the caret sits on the character.
    // Warning: **這一下要趕在第一幀之前**，所以它留在這裏而不是只在 `settings::apply`
    // 裏——寬度錯了光標就離字兩格。`apply` 也推同一格（重載要用），兩遍是同一個
    // 答案，推兩次沒有代價。
    yumete_core::set_ambiguous_wide(match config.editor.ambiguous_width {
        yumete_config::Ambiguity::Wide => true,
        yumete_config::Ambiguity::Narrow => false,
        yumete_config::Ambiguity::Auto => {
            yumete_tui::ambiguous::ask_the_terminal_about_width().unwrap_or(false)
        }
    });
    // …and the language everything says itself in, before anything says
    // anything: a config error is a message too.
    //
    // The flag wins over the config, the way `-v` wins over `layout` — it was
    // typed for this run, and the config was typed once.
    //
    // 同上面那一格：`settings::apply` 也推它（重載要用），而這一下要趕在第一句話
    // 之前，所以兩邊都有。同一個判準、同一個答案。
    if let Some(language) = force_language
        .or_else(|| yumete_core::messages::Language::parse(&config.editor.language))
    {
        yumete_core::messages::set_language(language);
    }
    // **每一項設定推一遍，一處**（`yumete_tui::settings::apply`），不在這裏攤着
    // 一百多行 `editor.set_…`：`:reload-config` 要叫同一支——否則「啓動時認這個
    // 設定、重載時忘了它」是遲早的事。
    yumete_tui::settings::apply(&config, &mut editor, force_layout, force_language);
    // `--syntax` outranks the config and the extension both: it is this run's
    // answer about these files, and there is nothing further to guess from.
    let named_syntax = force_syntax
        .as_deref()
        .and_then(yumete_core::syntax::Syntax::parse);
    if let (Some(name), None) = (&force_syntax, named_syntax) {
        eprintln!("yumete: unknown syntax '{name}' — markdown, typst or text");
        return ExitCode::from(2);
    }
    editor.set_default_syntax(
        named_syntax.or_else(|| yumete_core::syntax::Syntax::parse(&config.editor.syntax)),
    );
    // Somewhere for a buffer with no file to keep its recovery copy. Only the
    // front end knows where the data directory is.
    // Where `:word-list global` writes, and where a reader's own dictionary is
    // read from — the front end's answer, because only it knows XDG.
    editor.keep_word_list_in(yumete_config::data_dir());
    // **`--export` runs here**, after the config has been applied and before
    // anything touches the data directory: the export reads the paper, the
    // layout and the ruby settings the way `:export` in the editor does.
    // `--encoding`: what the files named are in when that cannot be told.
    let guess = match force_encoding.as_deref() {
        None => None,
        Some(word) => match yumete_core::encoding::by_name(word) {
            Some(encoding) => Some(encoding),
            None => {
                eprintln!(
                    "yumete: no encoding called {word:?}; utf-8, gb18030, big5, shift-jis, euc-jp, euc-kr, utf-16le or utf-16be"
                );
                return ExitCode::from(2);
            }
        },
    };
    if let Some(format) = &export {
        return run_export(&mut editor, format, &files, out.as_deref(), guess);
    }
    if out.is_some() {
        eprintln!("yumete: --out only means something with --export");
        return ExitCode::from(2);
    }
    let drafts = yumete_config::data_dir().join("drafts");
    if std::fs::create_dir_all(&drafts).is_ok() {
        editor.keep_drafts_in(drafts);
    }
    // 版本號是構建期塞進來的、兩個目錄走 XDG，核心自己都看不見——`:version` 要印。
    editor.knows_the_build(VERSION);
    editor.knows_its_paths(
        yumete_config::config_dir().join("config.toml"),
        yumete_config::data_dir(),
    );
    // …and somewhere to remember which files were open. **Keyed by the
    // project**, so a novel and a codebase do not share one.
    //
    // **Always kept, whatever `session` says**. `session` only
    // decides whether a bare `yumete` reopens it; `-c` reopens it on the day
    // it is off, and it can only do that if the files were written down.
    //
    // Warning: **按項目，不按 cwd**。拿 `current_dir()` 做鑰匙的話，工作區又是
    // 命令行參數定的——**同一個項目從兩個目録打開得到兩份會話，兩個項目從同一
    // 個目録打開共用一份**。
    // Warning: **沒給路徑的那一支也要走 `book_root_of`**。只有一支走、另一支用生的 cwd 的話，`cd 卷一 && ye` 和 `ye .` 還是
    // 兩份會話。
    // A shot is a picture of the editor, not a session: it reads nothing of
    // where you have been, so the same keys draw the same frame anywhere.
    editor.set_remembering(config.editor.remember && !private && shot.is_none());
    // Nor what a crash left on this machine: a recovery copy beside the file
    // would put its question on one machine's frame and not another's.
    editor.set_reading_drafts(shot.is_none());
    let session_key = config_root.clone();
    if let Some(here) = session_key {
        editor.keep_session_in(yumete_config::data_dir().join("sessions"), &here);
    }
    // Before the files, so the files come up locked rather than being locked a
    // moment after they are on screen.
    if readonly {
        editor.set_readonly_default(true);
    }
    editor.set_pager(pager);
    mark("config", &mut marks);

    // The files, *after* the session's settings. Opening one may turn the page
    // horizontal — a file a schema calls a table is read across — and a setting
    // applied afterwards would be silently refused, so which layout you got
    // would depend on the order you named your files in.
    // **工作路徑在這裏定一次。** 照 helix：命令行給了一個**文件夾**就是它，給
    // 一個檔不動；什麼都沒給就是你敲 `ye` 的那個目録。項目路徑不另存——
    // `Editor::root()` 當場從工作路徑往上算（`.yumete`，然後 `.git`）。
    //
    // 於是它不跟着你翻到哪兒走：`gd` 跳進 homebrew 或 rustup 裏的源碼，`空格 f`
    // 照舊是這個項目。想搜別處是 `空格 F`（工作路徑）或者先 `:cd`。
    let mut opened_a_folder = None;
    let first_dir = files
        .first()
        .map(|first| std::path::PathBuf::from(yumete_config::expand_tilde(first)))
        .filter(|at| at.is_dir());
    match first_dir {
        Some(at) => {
            editor.set_root(&at);
            opened_a_folder = Some(editor.root());
        }
        None => {
            if let Ok(here) = std::env::current_dir() {
                editor.set_root(&here);
            }
        }
    }
    // **The first file named is the one shown**, as helix and vim open it:
    // `ye a.md b.md` opens on a.md, not b.md.
    let mut first_opened: Option<usize> = None;
    for file in &files {
        // **`ye 稿/` 開的是那本書，不是一個檔**：不走到 `Buffer::open` 上報「不是
        // 一個檔案」，「打開一本書」正是這個編輯器最常做的事。文件夾只定根，不開緩衝——文件樹會把它攤開。
        if std::path::Path::new(&yumete_config::expand_tilde(file)).is_dir() {
            continue;
        }
        if let Err(err) = editor.open_file_guessing(file, guess) {
            // **Asked, not refused**: a file too short to tell
            // has the picker open on it, and the editor starts to show it.
            let asked = err
                .get_ref()
                .is_some_and(|e| e.is::<yumete_core::encoding::Undecided>());
            if asked && (shot.is_some() || std::io::stdout().is_terminal()) {
                continue;
            }
            eprintln!("yumete: cannot open '{file}': {err}");
            return ExitCode::FAILURE;
        }
        first_opened.get_or_insert(editor.buffer_position().0.saturating_sub(1));
        // **`--syntax` outranks the extension**, as `--help` says: the default
        // above only decides where the name says nothing, so `ye --syntax=text
        // notes.md` is read as text, not Markdown.
        if let Some(syntax) = named_syntax {
            editor.set_syntax(syntax);
        }
    }
    if let Some(first) = first_opened.filter(|&first| first + 1 != editor.buffer_position().0) {
        editor.show_buffer_at(first);
    }
    // **An import opens as the file it would be**, changed and not yet
    // written, its report beside it: the reader reads it, the config check
    // marks what it would complain of, and `:w` writes it.
    if let Some(ready) = &imported {
        editor.open_report(&yumete_core::say!("ui.import-report"), &ready.report);
        if let Err(err) = editor.open_unsaved(&ready.path, &ready.text) {
            eprintln!("yumete: cannot open '{}': {err}", ready.path.display());
            return ExitCode::FAILURE;
        }
        first_opened.get_or_insert(editor.buffer_position().0.saturating_sub(1));
    }
    // **What came in on standard input** is the buffer this run is about.
    if let Some((text, ink)) = piped.as_mut() {
        editor.open_piped_inked(text, std::mem::take(ink));
        if let Some(stream) = inflow.take() {
            editor.take_inflow(text, stream.heard, stream.inlet);
        }
        if let Some(syntax) = named_syntax {
            editor.set_syntax(syntax);
        }
        first_opened.get_or_insert(editor.buffer_position().0.saturating_sub(1));
    }
    if first_opened.is_some() {
        editor.note_the_starting_place();
    }
    // **`ye 稿/` 開的是那本書，所以開完要看得見它。** 沒有一個檔可開的時候，
    // 那扇文件樹就是這一趟的答案。
    if let Some(root) = &opened_a_folder {
        editor.open_sidebar_at(root);
    }
    mark("open", &mut marks);
    // **What opening the file said, kept out of the wipe's way** (#388 again).
    // `set_status(String::new())` below clears the installation chatter so
    // none of it reaches the first frame, and it cannot tell that apart from
    // the one thing the open itself had to say — 「本檔案格式似乎是 Tab 分欄」
    // for a `.txt` that turned out to be a grid (#380). Captured here, put
    // back after the wipe, and still outranked by everything that speaks
    // later: `-t`, a broken config, a recovered draft.
    let opening_said = editor.take_open_notice();
    // With no file named, open what was open last time — five `:open`s every
    // morning is five too many. Only then: somebody who said which file they
    // wanted gets that file, and nothing else.
    // …and not when printing: `yumete --preview` and `yumete | cat` are a look at one
    // thing, not a return to work.
    let printing = force_preview || !std::io::stdout().is_terminal();
    let wants_last_time = config.editor.session || resume;
    let restored = if files.is_empty() && imported.is_none() && piped.is_none() && !printing && !fresh && wants_last_time {
        let opened = editor.restore_session();
        // The windows come back only with the files they show.
        if opened > 0 {
            editor.restore_windows();
        }
        opened
    } else {
        0
    };
    // **`-v` / `--horizontal` win over the layout a session kept**: the
    // session's view is replayed first, so the flag is applied after it.
    if let (true, Some(layout)) = (restored > 0, force_layout) {
        editor.set_layout(layout);
    }
    // **空手打開的那一屏**：沒給檔名、也沒從會話裏撈回什麼東西的時候畫（第 11 條）。
    //
    // Warning: **`--shot` 算「要畫」，不算「印出去」**——它畫的就是編輯器此刻的樣子，
    // 開場屏是那個樣子的一部分。`printing` 那一格把 `--shot` 也算成印（它只問
    // stdout 是不是終端），所以這裏照 752 行 `printing_now` 的判準，多問一句
    // `shot.is_none()`。
    let drawing = !(force_preview || (!std::io::stdout().is_terminal() && shot.is_none()));
    if files.is_empty() && imported.is_none() && piped.is_none() && drawing && restored == 0 {
        editor.opened_with_nothing();
    }
    // **第一次打開，機器上有 vim 的痕跡就直接換成 vim 鍵位**。
    //
    // 出廠是 helix 鍵位，而用 vim 的人遠多於用 helix 的。⚠ **一個 vim 讀者會以為
    // `ZZ`、`*` 壞了**，其實在 vim 鍵位下都是好的——只是他沒切過去，也沒人告訴他
    // 可以切。
    //
    // Warning: **只在第一次，而且只在偵測到的時候寫檔。** 沒偵測到就一個字都不動
    // 他的硬盤——yumete 平時**不寫配置文件**，建一個得有由頭。
    //
    // **A config already there says the keymap itself**: one
    // synced from another machine, or written by `--import` before the first
    // start. Switching this session to vim over it would contradict the file.
    //
    // **The note names `--import` when it would help**: LazyVim
    // or a helix config seen, read only to know they are there.
    let configured = yumete_config::config_dir().join("config.toml").exists();
    if brand_new && drawing && !configured && imported.is_none() {
        let env = |name: &str| std::env::var(name).ok();
        let lazyvim = import::nvim_dir(&env).and_then(|dir| import::lazyvim_sign(&dir)).is_some();
        let helix = import::helix_config_path(&env).is_some_and(|path| path.is_file());
        // Warning: **鍵名要寫成字面量。** 那條「文案網」測試掃的是 `say!("…")` 的寫
        // 法；把鍵名存進變量再傳給 `messages::say`，它就掃不到，於是報「在
        // messages.toml 裏可沒人說它」。
        let note = match (looks_like_a_vim_reader() || lazyvim, lazyvim, helix) {
            (true, lazyvim, _) => {
                editor.set_key_preset(yumete_core::KeyPreset::Vim);
                write_the_first_config();
                match lazyvim {
                    true => yumete_core::say!("start.now-vim-lazyvim"),
                    false => yumete_core::say!("start.now-vim"),
                }
            }
            (false, _, true) => yumete_core::say!("start.now-helix-config"),
            (false, _, false) => yumete_core::say!("start.now-helix"),
        };
        // **有開場屏就寫在屏上，沒有就寫命令行**。一句話只出一次。
        match editor.intro() {
            true => editor.says_at_the_start(note),
            false => editor.set_status(note),
        }
    }
    mark("session", &mut marks);
    // Which ruby dialect to lay out: whatever the config names, else the one
    // the file's extension implies.
    // The reader's own 用字 groups (#233) — a novel's names, which no built-in
    // 異體字表 can hold.


    // The built-in Yume IME (Feature #27): load the configured scheme's tables
    // from the data directory. When the data is absent the session is
    // unavailable and Insert mode simply types plain ASCII — which is also what
    // happens for a scheme whose tables are not installed, since only 靈明 ships
    // with yumete.
    // Two different things live in yume's data, and they deserve different
    // answers.
    //
    // The **language model** — word frequencies and the 詞彙表, both of them
    // scheme-independent — is what `w`, `b` and `e` walk by, and it is what
    // makes this editor's word motion better than an editor's has any right to
    // be. Twenty-seven milliseconds, and everybody gets it.
    //
    // The **碼表** is another hundred and nine, and it is only of use to
    // somebody who came here to type 宇浩. Loading it for everyone means every
    // launch pays for an input method most of them did not ask for. So it
    // waits for `:yume-scheme`.
    mark("ruby", &mut marks);
    // **What is installed is what the editor offers** (#169). A directory scan,
    // not a compiled-in list: `schemes/*.toml` under any of the data
    // directories names a scheme, and yume-core sorts what it is given into
    // menu order. It reads a few kilobytes of TOML and touches no table, so it
    // is cheap enough to do before anything is drawn — and it has to be, since
    // `--shot` and `--timing` both run the whole launch and would otherwise
    // draw a menu of schemes this build does not have. Nothing found leaves the
    // built-in five standing.
    if yumete_ime::discover(&yumete_config::data_search_dirs()) > 0 {
        let found: Vec<(&str, &str)> = Scheme::all()
            .into_iter()
            .map(|s| (s.tag(), s.found_name()))
            .collect();
        yumete_core::command::set_schemes(&found);
    }
    // `:settings <name>` completes the panel's settings by their TOML paths;
    // the core cannot read the table, so it is handed over.
    let settings: Vec<(String, &'static str)> =
        yumete_config::panel::all_rows().iter().map(|s| (s.path(), s.label)).collect();
    yumete_core::command::set_setting_names(&settings.iter().map(|(p, l)| (p.as_str(), *l)).collect::<Vec<_>>());
    mark("schemes", &mut marks);
    let wanted = Scheme::from_tag(&config.ime.scheme).unwrap_or_else(Scheme::first);
    let page_size = config.panel.page_size;
    let annotation = (config.ime.annotation_modes.clone(), config.ime.annotation.clone());
    let start_scheme = config.ime.start;
    // 上屏方式 (Feature #209). `None` is 「whatever the scheme's own default is」
    // and has to stay a `None` all the way down, or a config that says nothing
    // would pin 拼音's 整句 onto every 形碼 scheme.
    let commit = config
        .ime
        .commit
        .as_deref()
        .and_then(CommitStrategy::from_str_tag);
    // 候選面板 (Feature #211) — the other axis, and a plain value: `full` is a
    // real answer, not「ask the scheme」.
    let panel = config.panel.display;
    // 正在打的那一段寫在哪——面板畫不畫之外的另一格。
    let preedit = config.panel.inline_preedit;
    // 字集過濾、排序與整句字集軌, Yume's defaults unless said.
    let charsets = yumete_ime::Charsets::from_words(
        &config.ime.charset,
        &config.ime.charset_sort,
        &config.ime.lanes,
    );
    let charsets_at_load = charsets.clone();
    // 單字派, both copies, Yume's defaults unless said.
    let single_chars = yumete_ime::SingleChars::from_words(
        &config.ime.single_char,
        &config.ime.sentence_single_char,
        &config.ime.word_show,
    );
    // **The app's word lists and yumete's own** are read and written only by a
    // session somebody types in: a picture or a preview reads nobody's words.
    let keeps_words = shot.is_none() && !force_preview && !timing && std::io::stdout().is_terminal();
    let learn = config.ime.learn;
    // Read after the first frame rather than before it — see `yumete_tui::
    // Deferred`. Everything it loads is a keystroke away; the page is not.
    let annotation_at_load = annotation.clone();
    let load = move |ime: &mut ImeSession| -> String {
        *ime = ImeSession::language_only(wanted);
        yumete_tui::want_page_size(page_size);
        ime.set_page_size(page_size);
        // The modes and the one asked for, kept by the session for the
        // scheme `:yume-scheme` loads later.
        let (modes, mode) = &annotation_at_load;
        ime.set_annotation_modes(modes);
        ime.set_annotation(Some(mode.as_str()).filter(|m| *m != "off"));
        let said = match start_scheme {
            // …unless the config says this is a session for writing 漢字,
            // which for anybody who writes an input method it usually is.
            true => switch_scheme_at_startup(ime, wanted, (page_size, &annotation_at_load)),
            false => String::new(),
        };
        // After, not before: the line above may have replaced the session
        // wholesale with one built from the installed tables.
        ime.set_charsets(charsets_at_load.clone());
        ime.set_single_chars(single_chars);
        ime.set_commit_strategy(commit);
        ime.set_panel_display(panel);
        ime.set_inline_preedit(preedit);
        if keeps_words {
            ime.set_learn(learn);
            ime.set_user_word_roots(yumete_ime::UserWordRoots::of_this_machine());
        }
        said
    };
    // A preview prints and exits: there is no frame to be after, so it is read
    // now. So does `--timing`, which is measuring exactly this.
    let printing_now = force_preview || (!std::io::stdout().is_terminal() && shot.is_none()) || timing;
    let mut ime = ImeSession::empty(wanted);
    let deferred: Option<yumete_tui::Deferred> = match printing_now {
        true => {
            let said = load(&mut ime);
            if !said.is_empty() {
                editor.set_status(said);
            }
            None
        }
        false => Some(Box::new(load)),
    };

    // **拆分表在不在，和方案無關**。它嵌在二進制裏，載不載碼表都
    // 答得出——所以這一格撥在這裏，不跟着 `set_ime_available` 走：那一支只在
    // 真去載方案的那幾條路上叫得到，而 `空格 n` 一開始就按得動。
    editor.set_chaifen_available(ime.chaifen_available());
    mark("ime", &mut marks);
    // Word segmentation, driving `w`/`b`/`e` and the overlay. Best first:
    //
    // 1. Yume's own language model (Feature #63) — 1.25M weighted entries plus
    //    the 詞彙表, already loaded above and shared by reference.
    // 2. A user `segmentation.txt` in the data directory.
    // 3. The compact list bundled with yumete, which covers common prose only.
    // Yume's own model is the best of the three and is already loaded above,
    // whether or not the 碼表 is.
    // One answer, in `yumete_tui::choose_words`, so `:word-list reload` cannot
    // pick a different dictionary from the one start-up picked.
    //
    // **`--shot` reads the language layer too**, when it is installed: the
    // interactive loop reads it right after the first frame, which a shot never
    // reaches, and without it a picture of Chinese completion, word motions or
    // the segmentation overlay is a picture of something no reader sees. It
    // is the two tables only (tens of milliseconds), not the 碼表, and the
    // binary carries them, so the shot is the same on any machine that has no
    // Yume of its own installed.
    let language = (shot.is_some() && deferred.is_some()).then(|| ImeSession::language_only(wanted));
    editor.set_segmenter(yumete_tui::choose_words(language.as_ref().unwrap_or(&ime), config.editor.word_level));
    drop(language);
    // …and the readings, for `:ruby-auto`. Same source, different question:
    // the segmenter asks where a word ends, the reader asks how it is read.
    //
    // **A shot reads them when a command asks**, not before: `ime` is still
    // empty there, and reading the two tables for every picture would cost
    // every picture the time, though only `:check-typo`, `:ruby-auto` and the
    // meter ever ask. `\{ime}` below replaces this with the full session's.
    match shot.is_some() && deferred.is_some() {
        true => editor.set_reader(Box::new(yumete_ime::LazyReader::new(wanted))),
        false => editor.set_reader(Box::new(ime.reader())),
    }
    // …and the book's own words on top of whichever of the three it was. The
    // name on every page is the one word no dictionary has.
    editor.reload_project_words();
    // Warning: **`-v` on a program file is not an error, and not silent either.**
    // The setting is kept — the next buffer may well be a manuscript — but the
    // page in front of the reader is across, and a flag that appears to do
    // nothing is worse than one that says why.
    if force_layout == Some(Layout::Vertical) && editor.writes_code() {
        editor.set_status(yumete_core::say!("layout.code-is-horizontal"));
    } else if pager {
        editor.set_status(yumete_core::say!("cli.pager-q-quits"));
    } else {
        editor.set_status(opening_said.unwrap_or_default());
    }
    mark("words", &mut marks);
    if timing {
        let mut last = std::time::Duration::default();
        for (what, at) in &marks {
            println!("{what:>8}  {:.1?}", *at - last);
            last = *at;
        }
        println!("{:>8}  {last:.1?}", "total");
        return ExitCode::SUCCESS;
    }

    // `-t` is the writer saying "this is a table" about a file no schema names.
    //
    // **Here, not up with the other setup.** `enter_table` answers on the
    // status line, which `set_status(String::new())` above wipes on the way
    // out of setup so none of the installation chatter reaches the first
    // frame. Run right after the files were opened, a file `-t` refused
    // («「x.csv」不像表格——每行要有同樣多的欄») would have its refusal wiped
    // before anything was drawn: `-t` would look like it had simply ignored
    // you, while `t t` on the same file explained itself (#388).
    if force_table {
        editor.enter_table();
    }

    // A config file that does not parse is worth one line: silence is how a
    // typo comes to look like a setting that does not work. **After `-t`**,
    // because a broken config outranks a file that is not a grid.
    // **再加上那幾格只有前端判得了的**：`syntax`／`table_rules`／
    // `indent_hint`／`[sidebar]` 的判準在 `yumete-core` 裏，而 `yumete-config` 是
    // 它的兄弟、看不見它。見 [`yumete_tui::settings::complaints`]。
    let mut config_problems = config_problems;
    config_problems.extend(yumete_tui::settings::complaints(&config));
    // What is wrong in the key tables, at every start-up; the keys a table
    // took from a command, at the first start-up after they change.
    let mistakes = editor.key_mistakes();
    if !mistakes.is_empty() {
        config_problems.push(mistakes.join(" · "));
    }
    // Remembered for each project config: two projects can take different
    // keys with the same tables, and switching between them is no news.
    let project_config = config_root.as_deref().and_then(yumete_config::local_config_path);
    if yumete_tui::settings::taken_keys_are_news(&editor.taken_keys(), &yumete_config::data_dir(), project_config.as_deref()) {
        config_problems.extend(editor.taken_keys_note());
    }
    if !config_problems.is_empty() {
        for problem in &config_problems {
            eprintln!("yumete: {problem}");
        }
        editor.set_status(config_problems.join(&yumete_core::say!("label.comma")));
    }
    // **恢復那一問要在按鍵之前擺出來**，因為它就是開檔那一刻的事。
    //
    // Warning: **而且要在 `--shot` 那一支之前**：開檔時的通知若排在出圖之後，
    // 離屏就永遠拍不到它們。§5.55：拍照的工具看不見人看得見的東西，比 bug 還糟。
    // `--shot` 自己不讀會話也不讀草稿（`set_remembering`、`set_reading_drafts`），
    // 所以這兩句在它的圖上不出現——同一串鍵在哪台機器上都畫同一幀。
    if restored > 0 {
        editor.set_status(yumete_core::say!("cli.picked-up-where-you-left-off", restored));
    }
    // Recovered work outranks a config typo for the one status line there is.
    // Only the editor has one; the preview prints its own notice instead.
    editor.announce_recovery();
    // Every picture from here on — `--shot`, `--html`, and `:shot` inside the
    // editor — carries the build under it, so a shot in a bug report says what
    // it is a picture of.
    yumete_tui::set_build(VERSION);
    // **`--ansi` asks for the writing to be WxH**, not the frame: the frame
    // is drawn larger by the status line and the rest it leaves out, and the
    // keys are pressed at that size, so `j` walks the page that is printed.
    let page_asked = shot;
    let shot = match shot_ansi {
        true => shot.map(|(w, h)| yumete_tui::room_for_the_page(&editor, &config, w, h)),
        false => shot,
    };
    let mut settings_page = None;
    let mut genda_page = yumete_tui::genda_page::Seat::default();
    let mut words_page = yumete_tui::words_page::Seat::default();
    // **The screen the keys are pressed in front of**, kept from the first key
    // to the picture: the view a key leaves is the view the next key scrolls.
    let mut screen = shot.map(|(width, height)| yumete_tui::Offscreen::new(width, height));
    if let Some(pressed) = &keys {
        // Warning: **`\{ime}` 之後那幾個鍵走輸入法**。`--keys` 一律直接叫
        // `editor.on_key` 的話，**離屏拍不到任何 preedit**——而輸入法是這個編輯器最不一樣
        // 的那一塊，這個倉的審查方法又是截圖。同一個形狀的坑：離屏繞開控制器，
        // 「前端在把鍵交給引擎之前派掉的那幾個鍵」那一整族 bug 一個都拍不到。
        //
        // Warning: **數據要先載進來。** `--shot` 下它本來是推遲到第一幀之後的（見
        // `yumete_tui::Deferred`），而 `--keys` 跑在那之前。只有真的要用輸入法的時候纔
        // 載，不然每一張圖都要多等那幾百毫秒。
        if pressed.contains("\\{ime}") {
            // Warning: **要的是碼表，不只是語言層。** `load` 那一支建的是
            // `ImeSession::language_only`，只有在配置說「這一趟是寫漢字的」的時候纔往下
            // 載碼表；不載的話 `input()` 只是把字母堆起來，空格一按原樣上屏（實測打
            // `wo` 空格出來的就是 `wo`）。
            let said = switch_scheme_at_startup(&mut ime, wanted, (page_size, &annotation));
            if !said.is_empty() {
                editor.set_status(said);
            }
            // Warning: **讀音表要跟着換過來**。
            // `switch_scheme_at_startup` 是整個 `*ime = full` 換掉的，而
            // `Editor` 手上那份 reader 是**上一個會話的快照**（`ime.reader()`
            // 拷的是注解表）。不補這一句，`available()` 永遠是 false：狀態欄寫着
            // `[中 靈明]`、十四兆也真的載進來了，而 `:view-meter` 旁邊永遠空着、
            // `:ruby-auto` 永遠說「拆分表沒裝」——**於是平仄和注音這兩塊離屏根本
            // 審不了**，而這個倉審前端就是靠拍照。
            //
            // 互動那一支在它自己那次延遲載入之後緊跟着就補了（`yumete-tui`
            // 的 `editor.set_reader(Box::new(ime.reader()))`），這裏照抄。
            editor.set_reader(Box::new(ime.reader()));
            // Warning: **那三個配置也要補上**。`load` 那一支
            // 在換完方案之後緊跟着撥這三格，而這裏是另一條路——不撥的話
            // `[ime] commit`、`[panel] display`、`[panel] inline_preedit` 離屏整
            // 個不生效：六種 `inline_preedit × display` 的組合畫出來**逐字節相
            // 同**，而真機各
            // 畫各的。配置那一族的畫面就離屏審不了。
            ime.set_charsets(charsets.clone());
            ime.set_single_chars(single_chars);
            ime.set_commit_strategy(commit);
            ime.set_panel_display(panel);
            ime.set_inline_preedit(preedit);
            // Warning: **還要告訴編輯器輸入法在不在。** 這一格是 `Need::Scheme` 那一道閘
            // 問的（`words.rs`），不補的話離屏下 `:yume-panel`/`:yume-inline-preedit`/
            // `:chaifen` 一律答「還不行，需要：載入碼表」，而同一幀的狀態欄已經
            // 寫着 `[中 靈明]`。互動那一支每一輪都撥一次。
            editor.set_ime_available(ime.available());
        }
        // **設定檔的毛病，離屏也要看得見**。它不開進程、不碰磁碟、
        // 不等人，算一遍就答得出——所以它歸這一支，同 `settings_request` 那一族；
        // 真的語言服務器留給循環，那一種要等一個程序回話。
        //
        // Warning: **按鍵之前一次，之後一次**，而互動那一支只要後面那一次。
        // 之前：`空格 d`「這一行說了什麼」是一個**鍵**，擺在後面離屏永遠答「這
        // 一行没有診斷」，而同一幀的槽邊已經畫着那個標記。之後：按鍵自己開得出
        // 一個配置檔來（`:settings` 再按 `e`），那一份還没人看過。第二趟碰上同
        // 一個緩衝區自己收攤——`ConfigWatch` 記着版本號。
        let mut watch = yumete_tui::settings::ConfigWatch::default();
        watch.follow(&mut editor);
        (settings_page, genda_page, words_page) = press(&mut editor, pressed, &config, &mut ime, screen.as_mut());
        watch.follow(&mut editor);
        // …and `:check-config` is answered **after** the keys, because it is a
        // key that asks. Reading two small files is not 「needs the loop」.
        yumete_tui::settings::answer_config_check(&mut editor);
    }
    // Asked for on the command line, and run the same way `:tutor` runs it.
    if tutor {
        let _ = editor.execute(":tutor");
    }
    // **`--grep … --open` / `--files … --open`**：詞在命令行上已經打過了，進去就
    // 該是「已經找完」的那個樣子。
    if g.open {
        let scope = match g.project {
            true => Where::Project,
            false => Where::Working,
        };
        if let Some(pattern) = &grep {
            {
                let s = editor.search_mut();
                s.case = g.case.unwrap_or_default();
                s.whole = g.word;
                s.regex = g.regex;
                s.fuzzy = g.fuzzy;
                s.hidden = g.hidden;
                s.ignored = g.ignored;
                s.include = g.include.clone();
                s.exclude = g.exclude.clone();
                (s.glyphs, s.pinyin) = g.chinese;
            }
            editor.open_search_with(pattern, scope);
        }
        if let Some(pattern) = &listing {
            let root = match g.project {
                true => editor.project_root(),
                false => editor.working_dir(),
            };
            // **走檔那四個開關進編輯器那條路也真的生效**，同印出來那條路：寫死
            // `Sieve::default()` 的話，`ye --files --hidden --open` 開出來的挑選器
            // 裏一個點文件都沒有，而 `--help` 說它管用。進去之後 `A-h` 就從這一格
            // 往下轉。
            //
            // Warning: **`uncapped` 不撥**：和 `run_files` 那一邊不同，這一趟交給的是一扇
            // 有畫面的面板，走查那兩道閘護的正是畫面那條線程。
            let sieve = yumete_core::editor::Sieve {
                hidden: g.hidden,
                ignored: g.ignored,
                include: g.include.clone(),
                exclude: g.exclude.clone(),
                uncapped: false,
            };
            editor.open_file_picker_with(pattern, root, sieve);
        }
    }
    if let Some((width, height)) = shot {
        // **一幀也要算一次改動條。** 互動的循環是停手 300 毫秒纔算，離屏出圖没有
        // 那個循環——不補這一句，`--keys` 打進去的改動在圖上永遠看不見，而所有
        // 的驗證都是看圖。
        editor.vcs_tick();
        // **Say what this picture cannot show.** `--keys` presses into the core
        // (`press` calls `editor.on_key`), and the IME lives one crate up in
        // the front end: composing, the candidate panel, and every `:yume`
        // command are handled by the interactive loop, which `--shot` never
        // enters. A `:yume …` leaves its request on the editor for that loop to
        // pick up — so a request still sitting here is one nobody will ever
        // act on, and the frame below is of a session where the command did
        // nothing at all. Drawn without a word, it leaves a reviewer certain the
        // input method is simply blank (#385).
        //
        // Standard error, not standard out: the picture itself stays a picture.
        //
        // And it is a **family**, not one case: the core answers nine kinds of
        // request by leaving them on the editor for the front end, and this
        // path picks up none of them. Naming the ones actually left is cheap
        // and does not go stale — a tenth added tomorrow shows up here the day
        // somebody uses it.
        // Warning: **Two of them this path can honour, and should** (#470). The
        // colours are globals settled before anything is drawn, not state the
        // loop owns — so `:theme`, `:theme-mode` and `:theme-fill` work here
        // exactly as they do in the editor, and a reviewer asking 「what does
        // `:theme-fill` (on) look like」 gets the answer instead of a warning.
        // The ones below genuinely need the loop: they hold an input method, a
        // child process, the clipboard or the window system.
        take_the_colours(&mut editor, &config);
        let mut unheard: Vec<String> = Vec::new();
        if let Some(asked) = editor.take_scheme_request() {
            // Warning: **印出去的要是打得出來的那一行**。`asked` 是核心和前端之間的
            // 暗號，不是命令：`:yume-which` 傳的是 `?`，照印就成了「`:yume ?` did
            // nothing」，而 `:yume ?` 這一行輸進去是被拒的。這一族的命令帶連字符
            // （`:yume-which`、`:yume-installed`……），暗號不帶。
            //
            // 認得出的就還原成真名字，認不出的（方案標籤）本來就是 `:yume-scheme`
            // 的參數。
            let line = match asked.as_str() {
                "?" => ":yume-which".to_string(),
                "~" => ":yume-installed".to_string(),
                "!" => ":yume-builtin".to_string(),
                "where" => ":yume-where".to_string(),
                rest if rest.starts_with("lang:") => ":yume".to_string(),
                rest if rest.starts_with("commit:") => ":yume-commit".to_string(),
                rest if rest.starts_with("panel:") => ":yume-panel".to_string(),
                rest if rest.starts_with("inline-preedit:") => {
                    ":yume-inline-preedit".to_string()
                }
                rest => match rest.strip_prefix('=') {
                    Some(path) => format!(":yume-table {path}"),
                    None => format!(":yume-scheme {rest}"),
                },
            };
            unheard.push(line);
        }
        // Warning: **the names here are names, and they rot.** A command renamed
        // without this list hearing about it leaves the one notice whose whole
        // job is to say 「what you typed did nothing」 naming a command that
        // does not exist. `tests/suite/inert_notice.rs` holds the printed names to the
        // table.
        if editor.take_annotation_request().is_some() {
            unheard.push(":yume-annotation".into());
        }
        if editor.take_preview_request().is_some() {
            unheard.push(":preview".into());
        }
        if editor.take_open_request().is_some() {
            unheard.push("gx".into());
        }
        if editor.take_shell_request().is_some() {
            unheard.push("a shell command".into());
        }
        if editor.take_clipboard_request().is_some() {
            unheard.push("the system clipboard".into());
        }
        if editor.take_screenshot_request().is_some() {
            unheard.push(":shot".into());
        }
        // 語言服務器是循環裏的一個進程，一幀畫不出它來。不在名單上的話 `空格 k`
        // 拍出來永遠是「問問這是什麽……」，看着像功能壞了。字典不在這裏——它是
        // `frame_to` 自己答得了的。
        if editor.take_hover_query().is_some() {
            unheard.push("Space k / Space K".into());
        }
        if editor.take_definition_query().is_some() {
            unheard.push("gd".into());
        }
        if editor.take_completion_query().is_some() {
            unheard.push("C-n".into());
        }
        // Warning: **底下四個也要在名單上**，不會自己冒出來：漏了就悄悄做了無事可
        // 做的事。看得最清楚的是剪貼板：`␣y`（寫）印那句提示而 `␣p`（讀）什麼都
        // 不印，就是同一塊板子兩種待遇。
        if editor.take_language_run().is_some() {
            unheard.push(":format / :run".into());
        }
        if editor.take_config_reload() {
            unheard.push(":reload-config".into());
        }
        if editor.take_clipboard_read().is_some() {
            unheard.push("␣p / ␣P".into());
        }
        if editor.take_words_request() {
            unheard.push(":word-list-reload".into());
        }
        if !unheard.is_empty() {
            eprintln!(
                "yumete: --shot draws one frame and never enters the editor's loop, so {} did nothing here.",
                unheard.join(", ")
            );
            eprintln!(
                "        The input method in particular is the front end's: composing and the"
            );
            eprintln!(
                "        candidate panel need a real terminal (a pty), not this."
            );
        }
        // The layout the flags asked for, before the picture is taken.
        let form = match (shot_ansi, page_asked) {
            (true, Some((width, height))) => yumete_tui::Form::Ansi { width, height },
            _ if shot_html => yumete_tui::Form::Html,
            _ => yumete_tui::Form::Text,
        };
        let mut screen = screen.unwrap_or_else(|| yumete_tui::Offscreen::new(width, height));
        let picture = screen.shot(
            &mut editor,
            &config,
            &mut ime,
            form,
            yumete_tui::Pages { settings: settings_page.as_ref(), genda: Some(&genda_page), words: Some(&words_page) },
        );
        // **A reader that walks away is not an error.** `--shot | head -5`, or a
        // `| grep -q`, closes the pipe as soon as it has what it came for, and
        // `print!` *panics* on that — a Rust backtrace printed where the frame
        // should be. `--grep` and `--files` have always answered a closed pipe
        // with a quiet success; the frame answers the same way.
        let mut sink = io::stdout();
        match write!(sink, "{picture}").and_then(|()| sink.flush()) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => return ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("yumete: --shot: {e}");
                return ExitCode::from(2);
            }
        }
        return ExitCode::SUCCESS;
    }
    if printing {
        preview(&editor, &config);
        return ExitCode::SUCCESS;
    }

    // **Somewhere to say what went wrong** (#300). The log lives beside the
    // drafts and the sessions in the data directory, not in `~/.config`: that
    // one holds what the reader writes for the program, this is what the
    // program writes for the reader.
    yumete_core::diag::log_to(yumete_config::data_dir().join("yumete.log"));
    yumete_core::diag::install_panic_hook();
    // **A hang leaves nothing behind** — no panic, no message, and the reader
    // can only say 「it froze」. A thread watching the loop's heartbeat turns
    // that into a line naming the stage it stopped in.
    yumete_core::diag::watch(std::time::Duration::from_secs(2));
    // **A panic must not be the end of the manuscript.** Caught here rather
    // than left to unwind out of `main`, because on this side of the call the
    // editor is reachable again: the screen goes back to normal, every dirty
    // buffer gets a recovery copy, and the reader is told where to look
    // instead of watching a backtrace scroll through an alternate screen that
    // is being torn down under it.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        yumete_tui::run(&mut editor, &mut config, &mut ime, deferred)
    }));
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(_) => {
            yumete_tui::restore_terminal();
            editor.stop_typesetting();
            let saved = editor.rescue_drafts();
            editor.save_session();
            let log = yumete_core::diag::path()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            eprintln!("{}", yumete_core::say!("cli.crashed", saved, log));
            return ExitCode::from(101);
        }
    };
    // **Closed from outside** (SIGHUP, SIGTERM) or the terminal gone: every
    // dirty buffer gets its recovery copy now, not at the next five-second
    // tick that will never come.
    if yumete_tui::hung_up() || outcome.is_err() {
        editor.rescue_drafts();
    }
    // A PDF still being typeset for `:export-as-preview` is given up, its
    // compiler stopped and its draft removed: `空格 o p` below
    // replaces this process without dropping anything.
    editor.stop_typesetting();
    // Written on the way out, whichever way out it was: an editor that only
    // remembered a clean exit would forget the session you most wanted back.
    // The view only on a clean one: after a panic the state it would be read
    // from is not to be trusted, and the last kept view stays.
    editor.keep_view(yumete_tui::settings::view_to_keep(&editor, &config));
    editor.save_session();
    // **`空格 o p` — 換個項目接着幹**。
    //
    // 不用按回車，也不必印一條命令讓人自己貼：這一趟
    // 的會話剛寫過、終端已經還原，剩下的就是**走過去，把自己換成那邊的
    // yumete**。`exec` 不開第二個進程，所以終端上看不出中間有過一步。
    //
    // Warning: **`chdir` 失敗要在 `exec` 之前查出來。** 目錄被刪了、權限不夠，這兩種
    // 在 `exec` 之後都無處可報——人看到的會是一個空白的終端。
    if let Some(there) = editor.take_reopen_request() {
        if let Err(err) = reopen_in(&there) {
            eprintln!("yumete: {}", yumete_core::say!("recent.cannot-go-there",
                there.display().to_string(), err.to_string()));
            return ExitCode::FAILURE;
        }
    }
    match outcome {
        // 0, or what `:quit-error` asked for: `git commit` reads it.
        Ok(()) => ExitCode::from(editor.exit_code()),
        Err(err) => {
            eprintln!("yumete: {err}");
            ExitCode::FAILURE
        }
    }
}

/// **收下核心擺在那裏的主題請求**（`:theme`／`:theme-mode`／`:theme-fill`）。
///
/// 顏色是畫之前就定下來的全局，不是主循環握着的狀態，所以離屏那條路也honour得了
/// （#470）。擺成一支是因為**兩處都要叫**：一鍵一收（見 [`press`]），和整串鍵跑完
/// 再收一次（最後那一鍵留下的那一個）。
fn take_the_colours(editor: &mut Editor, config: &yumete_config::Config) {
    if let Some((name, mood)) = editor.take_theme_request() {
        let said = yumete_tui::set_theme(config, name, mood);
        editor.set_status(said);
    }
    if let Some(on) = editor.take_fill_request() {
        let on = yumete_tui::theme::set_fill(on, config);
        editor.set_status(match on {
            true => yumete_core::say!("theme.fill-on"),
            false => yumete_core::say!("theme.fill-off"),
        });
    }
}

/// Press `keys` on the editor, for `--keys`.
///
/// The escapes are the ones a keyboard has and a string does not: `\e` Esc,
/// `\t` Tab, `\n` Enter, `\b` Backspace, `\u` `\d` `\l` `\r` the arrows,
/// and `\\` a backslash. Everything else is the character itself — including
/// 漢字, which arrive here the way the IME hands them over: while `r` is armed
/// a run of them is gathered and **committed**, because a commit is a string
/// and the difference from a key is the whole of what `r` does with it.
///
/// Warning: **`:settings` 之後的鍵歸那扇面板**，和主循環一樣。不接這一下，
/// `--shot --keys=':settings\nljj '` 拍到的永遠是面板剛開的樣子——而這個倉審前端
/// 就是靠拍照，一扇按不動的面板等於一扇沒法審的面板。回來的是那扇面板（要畫它）。
/// **主循環在兩個鍵之間做的事**，這裏一件都不許少（#406）。
///
/// `--keys` 一口氣餵完整串鍵，而真的循環在每一下之間畫一幀、收一批、把欠着的那幾
/// 件慢事做掉。少做一件，拍到的面板和人按出來的面板就不是同一扇——而這個倉審前端
/// 靠的就是拍照。
///
/// Warning: **每一個鍵之前叫一次，整串鍵之後再叫一次。** 少了第二次：
/// `--keys='\{space}f'` 的最後一下開了挑選器，而它的走查跑在旁邊，後面沒有鍵替它
/// 收——照片上 `0/0`，一條都沒有。搜索那一族也一樣，只是它總有鍵跟在後面，看不
/// 出來。
fn catch_up_with_the_loop(
    editor: &mut Editor,
    config: &yumete_config::Config,
    ime: &mut ImeSession,
) {
    // **設置那幾句，這一支自己答得出**。整個 `:yume-…` 家族當成「要事件循環」
    // 丟掉的話，`--keys=':yume-panel bottom\ni\{ime}dk'` 拍出來的是候選框——三檔
    // 候選欄一張照片都拍不成，而這個倉審前端就是靠拍照。
    // 答得出的那幾句只動會話上的一格（`yumete_tui::settings_request`）；答不出
    // 的原樣放回去，末了那一段照舊報「沒人接這一句」。
    if let Some(asked) = editor.take_scheme_request() {
        match yumete_tui::settings_request(ime, &asked) {
            Some(said) => editor.set_status(said),
            None => editor.defer_scheme_request(asked),
        }
    }
    if editor.take_owed_search() {
        editor.run_owed_search();
    }
    // **主題那兩格也是一鍵一收**。
    //
    // 它們是**一格**，不是一個隊列：`--keys=':theme bw\n:theme-mode light\n'` 要是
    // 整串鍵跑完纔收一次，第一句就被第二句頂掉——畫出來是出廠主題的淺色，而
    // `:theme bw` 一聲不吭地沒了。
    take_the_colours(editor, config);
    // **而且要等它跑完**（§5.93）。走磁碟那一趟跑在旁邊，主循環每一
    // 幀收一批；這裏沒有循環可等，所以就地等到底。按完 `Enter` 名單是空的，後面每
    // 一個 `j` 都會走在空名單上，而拍出來的照片卻是全的（拍的時候早收完了）。
    while editor.still_searching() {
        if !editor.collect_search_results() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    // 挑選器的名單同理：它也跑在旁邊。
    editor.wait_for_the_picker();
    // **全部替換也是欠着做的**：主循環一批八十毫秒、中間畫一幀報進
    // 度，而這裏沒有循環可畫——一口氣做完就是。不補這一下，`--shot` 拍到的是「按
    // 了 `y`，什麼都沒發生」。
    while editor.replacing_a_batch() {
        editor.run_a_batch_of_replacing();
    }
    editor.refresh_the_edited_file();
}

fn press(
    editor: &mut Editor,
    keys: &str,
    config: &yumete_config::Config,
    ime: &mut ImeSession,
    mut screen: Option<&mut yumete_tui::Offscreen>,
) -> (Option<yumete_config::panel::Panel>, yumete_tui::genda_page::Seat, yumete_tui::words_page::Seat) {
    let mut settings = yumete_tui::settings_page::Seat::default();
    // The typing trainer, on a clock that moves 200 ms a key: a picture of
    // its figures comes out the same every time.
    let mut genda = yumete_tui::genda_page::Seat::default();
    genda.tick = Some(200);
    let mut words = yumete_tui::words_page::Seat::default();
    // **`\{ime}` 撥一下這一格**：往後那幾個鍵交給輸入法，再按一次撥回來。
    let mut composing = false;
    let mut chars = keys.chars().peekable();
    while let Some(c) = chars.next() {
        // **兩個鍵之間補上主循環會畫的那一幀**。
        //
        // 走磁碟的那一趟搜索是**欠着的**：`Enter` 只記一筆，主循環先畫一幀
        // 「正在找…」再去跑（`run_owed_search`）。而 `--keys` 是一口氣餵完的，
        // 整串鍵都跑在那一趟之前的話，`--keys='\{space}/霜\n66jjjj'` 裏的每一個
        // `j` 走的都是**本文件那一檔的舊名單**，走完自己這一份就到頭，別的檔一處
        // 也去不了；而畫的時候那一趟已經跑完了，照片上名單是全的。看起來像「名單
        // 走不動」，其實是這支工具自己落後了一幀。
        //
        // 和底下 `gw` 那一處同一族（#406），也和這支函數開頭說的 `:settings`
        // 同一族：**主循環在兩個鍵之間做的事，這裏一件都不許少**，不然拍到的
        // 面板和人按出來的面板不是同一扇。
        catch_up_with_the_loop(editor, config, ime);
        // **…and the frame itself**, drawn as the loop draws it before every
        // key: measured for the keys (#516: a page no bigger than the window
        // has room for; `:vertical` is itself a key, so a 縱's length is asked
        // again before each one), drawn, and the span it showed handed back.
        // Pressed with no frame between them, `C-f` `C-d` `C-e` `zt` `zj` have
        // no view to scroll, the caret moves instead, and a picture checked
        // against nvim or helix differs where no reader's screen would.
        // Warning: **the same function as the loop's, not a copy of it**
        // ([`yumete_tui::Offscreen::between_keys`]): a copy drifts, and the
        // drift is a picture of a program nobody runs.
        if let Some(screen) = screen.as_deref_mut() {
            screen.between_keys(editor, config, ime, yumete_tui::Pages {
                settings: settings.panel.as_ref(),
                genda: Some(&genda),
                words: Some(&words),
            });
        }
        let key = match c {
            '\\' => match chars.next() {
                Some('e') => Key::Esc,
                Some('t') => Key::Tab,
                Some('n') => Key::Enter,
                Some('b') => Key::Backspace,
                Some('u') => Key::Up,
                Some('d') => Key::Down,
                Some('l') => Key::Left,
                Some('r') => Key::Right,
                // **`\^x` is Control-x**, caret notation, the way a terminal
                // has written it since teletypes. Without it a whole family of
                // keys both tutors teach — `C-o` `C-i` `C-r` `C-w` `C-a` `C-d` —
                // could not be pressed offscreen at all, and a bug on a key
                // nobody can send slips through review (#382's `End`).
                Some('^') => match chars.next() {
                    Some(c) => Key::Ctrl(c.to_ascii_lowercase()),
                    None => break,
                },
                // `\{name}` for the keys with names rather than letters.
                Some('{') => {
                    let mut name = String::new();
                    for c in chars.by_ref() {
                        if c == '}' {
                            break;
                        }
                        name.push(c);
                    }
                    // **`\{ime}` 撥一下「往後走不走輸入法」**。
                    // **`\{f3}`**, the typing trainer's 重打: the only
                    // function key it binds, and none of the editor's.
                    if name == "f3" {
                        genda.took(editor, ime, None, true);
                        genda.settle(editor, ime);
                        continue;
                    }
                    if name == "ime" {
                        composing = !composing;
                        // Warning: **撥開關的時候順手把它打開。** `:yume` (on) 走的是請求/回應
                        // 那條路，而那條路要互動循環來服務——`--shot` 沒有循環，工具自己
                        // 早就印過一句話說這件事。這裏直接撥會話上那兩格。
                        if composing {
                            ime.set_engaged(true);
                            if !ime.is_chinese() {
                                ime.toggle_language();
                            }
                        }
                        continue;
                    }
                    // `\{alt-.}` for the Meta chords. helix's tutor leans on
                    // them — `Alt-s` `Alt-.` `Alt-,` `Alt-;` `Alt-\`` — and
                    // without this none of that family could be pressed
                    // offscreen.
                    if let Some(rest) = name.strip_prefix("alt-") {
                        match rest.chars().next() {
                            Some(c) if rest.chars().count() == 1 => Key::Alt(c),
                            _ if rest == "enter" => Key::Alt('\n'),
                            _ => {
                                eprintln!("yumete: --keys: alt- wants one character, got {rest:?}");
                                std::process::exit(2);
                            }
                        }
                    } else if let Some(rest) = name.strip_prefix("ctrl-") {
                        // `\{ctrl-w}` and its family. `C-w` walks the regions
                        // (#293), and without this the one key that reaches a
                        // side panel from the writing could not be pressed
                        // offscreen — which is where the panels are looked at.
                        match rest.chars().next() {
                            Some(c) if rest.chars().count() == 1 => Key::Ctrl(c),
                            _ => {
                                eprintln!("yumete: --keys: ctrl- wants one character, got {rest:?}");
                                std::process::exit(2);
                            }
                        }
                    } else {
                    match name.as_str() {
                        "home" => Key::Home,
                        "end" => Key::End,
                        "pgup" => Key::PageUp,
                        "pgdn" => Key::PageDown,
                        "del" => Key::Delete,
                        "backtab" => Key::BackTab,
                        // **四個方向鍵與 `Tab`、`Enter`、`Esc`、退格**。缺了它們，
                        // 離屏驗不了「面板裏按下去會怎樣」那一整族：面板的提示行
                        // 寫着「↑ ↓ 上下移動」，寫腳本的人伸手就去拿 `\{down}`。
                        // `\n` `\e` `\b` 也認得，這裏多給一個寫得出名字的拼法。
                        "up" => Key::Up,
                        "down" => Key::Down,
                        "left" => Key::Left,
                        "right" => Key::Right,
                        "tab" => Key::Tab,
                        "enter" => Key::Enter,
                        "esc" => Key::Esc,
                        "bs" => Key::Backspace,
                        // Shift with an arrow, Home or End: the Windows keys
                        // select with them in Insert mode.
                        "shift-left" => Key::ShiftLeft,
                        "shift-right" => Key::ShiftRight,
                        "shift-up" => Key::ShiftUp,
                        "shift-down" => Key::ShiftDown,
                        "shift-home" => Key::ShiftHome,
                        "shift-end" => Key::ShiftEnd,
                        // **`\{space}` 也認**。字面的空格也管用，可一串鍵裏的空格
                        // 看不見，所以寫腳本的人伸手就去拿這個名字。
                        "space" => Key::Char(' '),
                        // Warning: **認不得的名字就地死掉，不是打一行就往下走**。
                        // `break` 的話這一串鍵**從這裏整個截斷**而退出碼仍然是 0
                        // ——`frames.sh` 的場景拍的就是錯誤信息，而金樣比對照樣是
                        // 綠的（它比的是「和上次一樣嗎」，上次也可以是錯的）。
                        // **`\{A-j}` 與 `\{C-d}`**，同上面那幾條的理由：沒有它們，
                        // 離屏驗不了任何一個 Alt 或 Ctrl 綁的鍵，包括搜索行上那個
                        // 繁簡拼音通配。大小寫原樣留着：`A-j` 和 `A-J` 是兩個鍵。
                        other if other.len() == 3 && other.as_bytes()[1] == b'-' => {
                            let c = other.chars().nth(2).expect("三個字符");
                            match other.chars().next() {
                                Some('A' | 'a') => Key::Alt(c),
                                Some('C' | 'c') => Key::Ctrl(c),
                                _ => {
                                    eprintln!("yumete: --keys: no key called {other:?}");
                                    std::process::exit(2);
                                }
                            }
                        }
                        other => {
                            eprintln!("yumete: --keys: no key called {other:?}");
                            std::process::exit(2);
                        }
                    }
                    }
                }
                Some(other) => Key::Char(other),
                None => break,
            },
            other => Key::Char(other),
        };
        // A commit is not a key, and with `r` armed that difference is the
        // whole behaviour (§5.2.3 ②): the IME hands the editor a *string*,
        // which may be two 字 long. Gather the run and commit it, so a picture
        // of `r` 打中文 shows what a reader would actually see.
        // Warning: **問的要和真編輯器同一個問題**：互動迴圈問的是「要不要開輸入法」，
        // 不是「吃不吃一個字符」——`mi`/`ma` 之後兩者的答案不同，問後者就會在圖上
        // 畫出一個真編輯器裏不會出現的候選框。離屏路徑和真路徑不許分家。
        // Warning: **Only a run that begins with a 漢字 or a full-width mark
        // is a commit**: an ASCII key answers the wait on its own, so
        // `mr(「` is `(` for the pair and `「` for what replaces it, not one
        // commit `(「` that answers the first wait and leaves the second open.
        if editor.wants_the_ime() {
            if let Key::Char(c) = key {
                let mut text = String::from(c);
                while let Some(&next) = chars.peek().filter(|_| !c.is_ascii()) {
                    if next.is_ascii() {
                        break;
                    }
                    text.push(next);
                    chars.next();
                }
                editor.insert_committed(&text);
                continue;
            }
        }
        // 面板開着：鍵歸它（`:` 除外——那是命令行，`:w`/`:q` 在那上面打）。
        // Warning: **和主循環同一支** `Seat`，不是抄一遍：抄本會分岔（漏掉「有改動
        // 不許一下走」的閘，把存盤的錯 `let _ =` 吞掉）。
        if settings.took(editor, Some(key)) {
            continue;
        }
        // The typing trainer's own keys, and its pad, as the loop lends it.
        if genda.took(editor, ime, Some(key), false) {
            genda.settle(editor, ime);
            continue;
        }
        // What yumete learned: every key but `:` is the page's.
        if words.took(editor, ime, Some(key)) {
            words.settle(editor, ime);
            continue;
        }
        if let Some(mut pad) = genda.lend_pad() {
            if !(composing && yumete_tui::offline_ime_key(ime, &mut pad, key)) {
                pad.on_key(key);
            }
            genda.take_back_pad(editor, pad);
            genda.settle(editor, ime);
            continue;
        }
        // **A value in its cell is typed with its own editor**, as the loop
        // lends it: the IME's span and every other key go to it.
        if let Some(mut cell) = settings.lend_cell() {
            if !(composing && yumete_tui::offline_ime_key(ime, &mut cell, key)) {
                cell.on_key(key);
            }
            settings.take_back_cell(cell);
            settings.settle(editor);
            continue;
        }
        // **走輸入法的那一段**（`\{ime}` 之間）。
        //
        // Warning: **這裏不許自己寫一份派發**。手抄一份「打字要用的那幾個鍵」——碼、
        // 空格、Enter、退格、選重數字、Esc——而真正那一支一直在長，就會分岔：離屏
        // 按 `;` 出「；」而真機出「辶」（靈明的選二）、`=` 離屏出 `=` 而真機翻頁、
        // 方向鍵離屏把光標移走並把字上到別處、`\t` 離屏插一個製表符而真機開面板。
        // **這個倉審前端靠的就是這張照片，那樣它在輸入法這一塊照的是另一個程序。**
        //
        // 叫的是互動循環叫的那一支（`yumete_tui::offline_ime_key`），連
        // 「這一鍵歸不歸輸入法」那三個判準都是同一份。
        if composing && yumete_tui::offline_ime_key(ime, editor, key) {
            continue;
        }
        editor.on_key(key);
        settings.settle(editor);
        genda.settle(editor, ime);
        words.settle(editor, ime);
    }
    // **最後一個鍵欠下的那幾件也要做完**：迴圈頂上那一下只補得了鍵**之間**的，
    // 而 `R y` 正是按在最後，`\{space}f` 也是（見 [`catch_up_with_the_loop`]）。不補這一下，照片上是「按了 `y`，什麼都沒發生」。
    catch_up_with_the_loop(editor, config, ime);
    (settings.panel, genda, words)
}

/// **管道那一邊的那幾個開關**（`ye --grep`）。
///
/// 出廠值就是面板的出廠值，只有一處不同：**名單不封頂**。面板封在 500 條，因為
/// 名單是拿來走的；管道印給別的程序看，少印一條就是錯一條。
struct Grep {
    case: Option<Case>,
    word: bool,
    regex: bool,
    fuzzy: bool,
    hidden: bool,
    /// 連 `.gitignore` 裏的一起搜（`--no-ignore`）。和上面那個是兩件事。
    ignored: bool,
    include: String,
    exclude: String,
    /// **繁簡、拼音**。出廠兩個都開——那是這個工具存在的理由：
    /// `ye --grep zhongguo` 開箱就搜得到「中國」。
    chinese: (bool, bool),
    /// 往上搜到項目的根，而不是當前目錄。
    project: bool,
    /// **染不染色**：`None` ＝ 接着終端機就染、進管道就不染（rg 的 `auto`）。
    colour: Option<bool>,
    /// **按檔分組印，還是一行一條**：`None` ＝ 跟着終端機走，同 `colour`。
    ///
    /// 像 rg 那樣按檔分組，好看得多。分組是**給人看的排版**，所以進了管道照樣一行一條自足的
    /// `檔:行:列:文字`——`xargs`、`awk` 那一頭讀的還是原來那個形狀。
    heading: Option<bool>,
    /// **開編輯器，別印到 stdout**。`--grep … --open` 開起來
    /// 面板已經在跑，`--files … --open` 開起來挑選器已經打好。
    ///
    /// 做成一個修飾旗標而不是另一對名字：所有別的開關（`--hidden`、`--project`、
    /// `--chinese=`…）白拿，只有一套詞彙要記；短名還串得起來（`-GO`）。
    open: bool,
}

impl Default for Grep {
    fn default() -> Grep {
        Grep {
            case: None,
            word: false,
            regex: false,
            fuzzy: false,
            hidden: false,
            ignored: false,
            include: String::new(),
            exclude: String::new(),
            // Warning: **不是 `(false, false)`。** 繁簡和拼音出廠都開着——那是這個工具
            // 存在的理由，`derive(Default)` 給的那一對正好是反的。
            chinese: (true, true),
            project: false,
            colour: None,
            heading: None,
            open: false,
        }
    }
}

/// **`ye --grep`**：照這些開關搜一趟，把 `檔:行:列:文字` 印出來就退出。
///
/// 退出碼照 grep 的規矩：找到 0、一處都沒有 1、說不通 2。
///
/// Warning: **這裏不另寫一個 grep。** 它撥的是面板撥的那一份狀態、跑的是面板跑的那一
/// 支（`Editor::run_the_search`）。另寫一份一定會和面板分岔——同一個形狀：離屏拍照
/// 那一支要是手抄一份輸入法派發，照出來的就是另一個程序。
///
/// Warning: **正文那一欄是命中前後各六十個字，不是整行。** 小說的一行是一整段，動輒幾
/// 千字——rg 印整行是因為代碼的一行是一行。要整行的話那是另一個開關的事。
/// **把命令行給的那幾個地方變成「搜哪裏」。**
///
/// 一個都沒給就是當前目錄——命令行的整個模型就是「我站在哪」，而
/// `ls`/`grep`/`rg`/`fd` 沒有一個例外。
///
/// Warning: **給了幾個就搜幾個**，不是只看 `first()`、把後面的一聲不吭地丟掉——
/// `ye --grep alpha d1 d2` 搜 `d1` 也搜 `d2`。
///
/// Warning: **`~` 要展開**，同倉裏別處，走 `expand_tilde`——不然
/// `ye --grep 霜 '~/書'` 答「`~` 不是一個目錄」。
///
/// Warning: **給一個檔也算數。** `rg pat file` 是最常見的用法。檔案交給它所在的目錄
/// 加一條只放它進來的 glob——同一套機器，不另開一條路。
fn places(what: &str, given: &[String], cwd: &std::path::Path) -> Result<Vec<(std::path::PathBuf, Option<String>)>, ExitCode> {
    if given.is_empty() {
        return Ok(vec![(cwd.to_path_buf(), None)]);
    }
    let mut out = Vec::with_capacity(given.len());
    for one in given {
        let path = std::path::PathBuf::from(yumete_config::expand_tilde(one));
        if path.is_dir() {
            out.push((path, None));
            continue;
        }
        if path.is_file() {
            let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(cwd);
            let name = path.file_name().map(|n| n.to_string_lossy().to_string());
            out.push((dir.to_path_buf(), name));
            continue;
        }
        eprintln!("yumete: {what}: no such file or directory: {}", path.display());
        return Err(ExitCode::from(2));
    }
    Ok(out)
}

/// **問題本身說不通**——一個字都不印，退出碼 2。
///
/// Warning: **「安安靜靜地說沒找到」是這支工具唯一不許犯的錯**：式子寫壞要是交退出
/// 碼 1，就和「真的一處都沒有」分不開，腳本分不出打錯字和沒結果。
fn the_question_will_not_parse(editor: &Editor, what: &str) -> Option<ExitCode> {
    let search = editor.search();
    if search.broken {
        eprintln!("yumete: {what}: that pattern will not compile");
        return Some(ExitCode::from(2));
    }
    if search.bad_glob {
        eprintln!("yumete: {what}: {}", editor.status());
        return Some(ExitCode::from(2));
    }
    None
}

/// **有沒有東西是沒看的**——說在 stderr 上，答案照印。
///
/// 四兆以上的檔跳過、走檔走到上限停了，都屬於這一種。
///
/// Warning: **這不改退出碼，除非一處都沒找到。** 照 rg 的分寸：答案拿得到就是 0，讀
/// 不了的那幾個檔在 stderr 上說一聲——跳過一個大檔就讓整趟失敗，比沉默還糟。
/// 可是**一處都沒有、而且確實沒看全**的時候，「沒找到」就是一句假話，那時交 2。
fn what_was_not_looked_at(editor: &Editor, what: &str) -> bool {
    let search = editor.search();
    let mut incomplete = false;
    if search.cut {
        eprintln!("yumete: {what}: the walk stopped early; this is not the whole answer");
        incomplete = true;
    }
    // **The file this output is going to was not searched** — it cannot be,
    // and reading it would feed the search its own answers until the disk
    // filled (one such line can reach 315 GB). Said, not silent: a
    // search that skips a file and keeps quiet is the one thing this tool may
    // not do. It does not make the answer incomplete in the sense above — the
    // skipped file holds nothing but this run's own output — so the exit code
    // is left alone.
    if let Some(name) = search.own_output.as_deref() {
        eprintln!(
            "yumete: {what}: not searching {name} — it is where this output is going"
        );
    }
    incomplete
}

/// `ye --import-word PATH… [--out DIR] [--overwrite] [--original]`: each
/// Word file, and each one in a folder named, written out as Markdown. The
/// path written goes to stdout, one a line; how many tracked changes a file
/// had, and anything wrong, go to stderr, and the exit is non-zero when any
/// file was not converted.
fn run_import_word(paths: &[String], out: Option<&str>, overwrite: bool, original: bool) -> ExitCode {
    use yumete_core::word;
    if paths.is_empty() {
        eprintln!("yumete: --import-word wants a Word file or a folder of them");
        return ExitCode::from(2);
    }
    if !word::pandoc_is_installed() {
        eprintln!("yumete: {}", yumete_core::say!("import-word.no-pandoc"));
        return ExitCode::from(1);
    }
    let paths: Vec<std::path::PathBuf> =
        paths.iter().map(|p| std::path::PathBuf::from(yumete_config::expand_tilde(p))).collect();
    let out = out.map(|o| std::path::PathBuf::from(yumete_config::expand_tilde(o)));
    let options = word::Options { out, overwrite, original };
    let planned = word::plan(&paths, &options);
    if planned.is_empty() {
        eprintln!("yumete: --import-word found no .doc or .docx there");
        return ExitCode::FAILURE;
    }
    let mut failed = false;
    for (source, target) in planned {
        let done = target.and_then(|target| word::convert(&source, &target, &options).map(|made| (target, made)));
        match done {
            Ok((target, made)) => {
                println!("{}", target.display());
                for path in made.original.iter().chain(&made.media) {
                    println!("{}", path.display());
                }
                let told = match (&made.original, made.revisions) {
                    (Some(draft), n) => Some(yumete_core::say!("import-word.revisions-kept", source.display(), n, draft.display())),
                    (None, 0) if original => Some(yumete_core::say!("import-word.no-revisions", source.display())),
                    (None, 0) => None,
                    (None, n) => Some(yumete_core::say!("import-word.revisions", source.display(), n)),
                };
                if let Some(told) = told {
                    eprintln!("yumete: {told}");
                }
            }
            Err(why) => {
                eprintln!("yumete: {}: {why}", source.display());
                failed = true;
            }
        }
    }
    match failed {
        true => ExitCode::FAILURE,
        false => ExitCode::SUCCESS,
    }
}

/// `ye --export FMT [WORD…] FILE…`: each file written out beside itself with the new
/// extension, or at `--out` when one file is named. The path written goes to
/// stdout, one a line, so a script can pick it up; anything wrong goes to
/// stderr with a non-zero exit.
///
/// `pdf` is `typst compile`: a Typst file as it is, Markdown through the
/// editor's own Typst export into a file beside the source (so images and
/// includes resolve as they would in the `.typ`), compiled and removed.
fn run_export(
    editor: &mut Editor,
    format: &str,
    files: &[String],
    out: Option<&str>,
    guess: Option<&'static yumete_core::encoding::Encoding>,
) -> ExitCode {
    let format = format.trim().to_ascii_lowercase();
    let known = ["html", "htm", "typst", "typ", "epub", "docx", "csv", "tsv", "pdf"];
    if !known.contains(&format.as_str()) {
        eprintln!("yumete: --export takes html, typst, epub, docx, csv, tsv or pdf, not '{format}'");
        return ExitCode::from(2);
    }
    // **The export's words**, as `:export` takes them:
    // `ye --export epub vertical jlreq page=A5 book.md`. A word misspelt is
    // said, not opened as a file; a file really named `vertical` is
    // `./vertical`.
    let mut named: Vec<String> = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    for arg in files {
        match editor.take_export_word(arg) {
            Some(Ok(())) => words.push(arg),
            Some(Err(why)) => {
                eprintln!("yumete: {why}");
                return ExitCode::from(2);
            }
            None if yumete_core::export::looks_like_a_path(arg) => named.push(arg.clone()),
            None => {
                eprintln!("yumete: {}", yumete_core::say!("export.no-such-word", arg));
                return ExitCode::from(2);
            }
        }
    }
    let files = &named[..];
    if files.is_empty() {
        eprintln!("yumete: --export wants a file to export");
        return ExitCode::from(2);
    }
    if out.is_some() && files.len() > 1 {
        eprintln!("yumete: --out names one file, and {} were given", files.len());
        return ExitCode::from(2);
    }
    if let Some(out) = out {
        let path = std::path::PathBuf::from(yumete_config::expand_tilde(out));
        if out.ends_with(['/', '\\']) || path.is_dir() {
            eprintln!("yumete: --out names the file to write, and {out} is a folder");
            return ExitCode::from(2);
        }
    }
    if format == "pdf" && !typst_is_installed() {
        eprintln!("yumete: --export pdf needs the `typst` compiler on the PATH");
        eprintln!("get it from https://github.com/typst/typst/releases, or `brew install typst`");
        return ExitCode::from(1);
    }
    // What Typst cannot set, said once for the run, not for each file. A
    // Typst file compiled to PDF is set as it is written.
    let ignored = yumete_core::export::typst_ignores(editor.export_settings());
    if matches!(format.as_str(), "typst" | "typ" | "pdf") && !ignored.is_empty() {
        eprintln!("yumete: {}", yumete_core::say!("export.not-for-typst", ignored.join(", ")));
    }
    let ignored = yumete_core::docx::ignores(editor.export_settings());
    if format == "docx" && !ignored.is_empty() {
        eprintln!("yumete: {}", yumete_core::say!("export.not-for-docx", ignored.join(", ")));
    }
    let sources: Vec<std::path::PathBuf> =
        files.iter().map(|f| std::path::PathBuf::from(yumete_config::expand_tilde(f))).collect();
    let clashes = clashes_in_the_batch(&sources, &format, out);
    let mut failed = false;
    for (source, clash) in sources.into_iter().zip(clashes) {
        if !source.is_file() {
            eprintln!("yumete: {}: not a file", source.display());
            failed = true;
            continue;
        }
        if let Some(why) = clash {
            eprintln!("yumete: {}: {why}", source.display());
            failed = true;
            continue;
        }
        if let Err(err) = editor.open_file_guessing(&source, guess) {
            eprintln!("yumete: {}: {err}", source.display());
            failed = true;
            continue;
        }
        // A Typst file is compiled as it is written: its own `#set page`
        // and `#set text` decide, so the words typed for this run are said
        // to be left out rather than dropped without a word.
        let typst = editor.current_buffer().syntax() == yumete_core::syntax::Syntax::Typst;
        if format == "pdf" && typst && !words.is_empty() {
            eprintln!("yumete: {}", yumete_core::say!("export.typst-sets-its-own", source.display(), words.join(", ")));
        }
        let result = match format.as_str() {
            "pdf" => export_pdf(editor, &source, out),
            _ => export_one(editor, &source, &format, out),
        };
        match result {
            Ok(path) => println!("{}", path.display()),
            Err(why) => {
                eprintln!("yumete: {}: {why}", source.display());
                failed = true;
            }
        }
    }
    match failed {
        true => ExitCode::FAILURE,
        false => ExitCode::SUCCESS,
    }
}

/// **Every output of the batch against every input and every other output,
/// before anything is written.** The editor's own guard knows only the files
/// opened so far, so on its own `ye --export typst ch1.md ch1.typ` (which is
/// what `ye --export typst *` runs) would write `ch1.md`'s export over the
/// finished `ch1.typ` before it refused the second file, and `a.md` beside
/// `a.typ` would both go to `a.html`, the second over the first.
/// A source whose output is another source named here, or the output of
/// another source too, is refused — all of the sources that share an
/// output, not the later ones, as which one is "later" is the shell's
/// sorting, not the writer's intent. A file exported onto itself is left
/// to the export, which says so in its own words.
fn clashes_in_the_batch(
    sources: &[std::path::PathBuf],
    format: &str,
    out: Option<&str>,
) -> Vec<Option<String>> {
    use yumete_core::buffer::{same_file, write_target};
    let real: Vec<bool> = sources.iter().map(|s| s.is_file()).collect();
    let targets: Vec<std::path::PathBuf> = sources.iter().map(|s| written_path(s, format, out)).collect();
    let resolved: Vec<std::path::PathBuf> = targets.iter().map(|t| write_target(t)).collect();
    let inputs: Vec<std::path::PathBuf> = sources.iter().map(|s| write_target(s)).collect();
    // Spelling resolved for a file not written yet, identity for a hard link.
    let onto_input = |i: usize, j: usize| resolved[i] == inputs[j] || same_file(&targets[i], &sources[j]);
    let onto_output = |i: usize, j: usize| resolved[i] == resolved[j] || same_file(&targets[i], &targets[j]);
    (0..sources.len())
        .map(|i| {
            if !real[i] || onto_input(i, i) {
                return None;
            }
            let onto = (0..sources.len()).find(|&j| j != i && real[j] && onto_input(i, j));
            if let Some(j) = onto {
                return Some(format!(
                    "not exported: its export would be written over {}, which is named here too",
                    sources[j].display()
                ));
            }
            let shared = (0..sources.len()).find(|&j| j != i && real[j] && !onto_input(j, j) && onto_output(i, j));
            shared.map(|j| {
                format!(
                    "not exported: it and {} would both be written to {}; export them one at a time with --out",
                    sources[j].display(),
                    targets[i].display()
                )
            })
        })
        .collect()
}

/// One file through the editor's own export, **judged by the file**: the
/// status line says written and refused alike, so what counts is whether the
/// target was written now. A refusal (a source the format cannot take, a
/// file with no table) is the status line's words and a failure.
fn export_one(
    editor: &mut Editor,
    source: &std::path::Path,
    format: &str,
    out: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    let target = written_path(source, format, out);
    let stamp = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| Ok((m.modified()?, m.len()))).ok();
    let before = stamp(&target);
    let said = editor.export_from_the_command_line(format, out)?;
    match stamp(&target) {
        Some(after) if Some(after) != before => Ok(target),
        _ => Err(said),
    }
}

/// Where `--export` put a file: `--out` as given, or beside the source.
fn written_path(source: &std::path::Path, format: &str, out: Option<&str>) -> std::path::PathBuf {
    match out {
        Some(out) => std::path::PathBuf::from(yumete_config::expand_tilde(out)),
        None => source.with_extension(match format {
            "typst" | "typ" => "typ",
            "html" | "htm" => "html",
            other => other,
        }),
    }
}

fn typst_is_installed() -> bool {
    yumete_core::export::typst_is_installed()
}

fn export_pdf(
    editor: &mut Editor,
    source: &std::path::Path,
    out: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    let target = written_path(source, "pdf", out);
    // **Never through a link onto the source**: `typst compile` writes
    // wherever it is told, so `--out out.pdf` with `out.pdf` a link to the
    // source would turn the source into a PDF. The other formats are asked
    // this by the editor's own guard; this one goes round it.
    use yumete_core::buffer::{same_file, write_target};
    if write_target(&target) == write_target(source) || same_file(&target, source) {
        return Err(yumete_core::say!("export.same-as-the-manuscript"));
    }
    let is_typst = editor.current_buffer().syntax() == yumete_core::syntax::Syntax::Typst;
    // A Typst file compiles as it is; anything else goes through the
    // editor's Typst export first, into a file beside the source.
    let (input, temporary) = match is_typst {
        true => (source.to_path_buf(), None),
        false => {
            // Beside the source (its images are relative to it), under a
            // name nothing there has: the draft is deleted afterwards, and a
            // file of the reader's own must never be the one deleted.
            let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let draft = (0..)
                .map(|n| match n {
                    0 => source.with_file_name(format!("{stem}.yumete-export.typ")),
                    n => source.with_file_name(format!("{stem}.yumete-export-{}-{n}.typ", std::process::id())),
                })
                .find(|p| !p.exists())
                .expect("an unused name");
            let draft_text = draft.to_string_lossy().into_owned();
            if let Err(why) = export_one(editor, source, "typst", Some(&draft_text)) {
                let _ = std::fs::remove_file(&draft);
                return Err(why);
            }
            (draft.clone(), Some(draft))
        }
    };
    let compiled = yumete_core::export::typst_command()
        .arg("compile")
        .arg(&input)
        .arg(&target)
        .output()
        .map_err(|e| yumete_core::messages::could_not_start("typst", &e).unwrap_or_else(|| format!("typst: {e}")));
    if let Some(draft) = temporary {
        let _ = std::fs::remove_file(draft);
    }
    let compiled = compiled?;
    if !compiled.status.success() {
        let said = String::from_utf8_lossy(&compiled.stderr);
        return Err(format!("typst compile failed\n{}", said.trim_end()));
    }
    Ok(target)
}

fn run_grep(pattern: &str, where_: &[String], g: &Grep) -> ExitCode {
    let ink = Ink(g.colour.unwrap_or_else(|| std::io::stdout().is_terminal()));
    let cwd = std::env::current_dir().unwrap_or_default();
    let roots = match places("--grep", where_, &cwd) {
        Ok(roots) => roots,
        Err(code) => return code,
    };
    let mut sink = std::io::stdout().lock();
    let mut found = 0usize;
    let mut incomplete = false;
    // **分組是給人看的，管道裏仍是一行一條。** rg 自己就是這個規矩：接着終端機
    // 的時候檔名自成一行、底下只寫行列與正文，兩個檔之間空一行；一旦 stdout 不
    // 是終端機，每一行都要自己說得出自己是哪個檔的。
    let grouped = g.heading.unwrap_or_else(|| std::io::stdout().is_terminal());
    let mut heading_shown: Option<String> = None;
    for (at, only) in roots {
        let mut editor = Editor::new();
        editor.set_root(&at);
        {
            let s = editor.search_mut();
            s.query = pattern.to_string();
            s.scope = match g.project {
                true => Where::Project,
                false => Where::Working,
            };
            s.uncapped = true;
            s.case = g.case.unwrap_or_default();
            s.whole = g.word;
            s.regex = g.regex;
            s.fuzzy = g.fuzzy;
            s.hidden = g.hidden;
            s.ignored = g.ignored;
            // 指名一個檔的時候，那條 glob 就是「只要它」。
            s.include = match &only {
                Some(name) => name.clone(),
                None => g.include.clone(),
            };
            s.exclude = g.exclude.clone();
            (s.glyphs, s.pinyin) = g.chinese;
        }
        // **印出來的路徑照你給的那個拼法**。搜索的
        // 根是 canonicalize 過的，照它拼出來 `ye --grep x alias` 會答
        // `realdir/f.md`——問的是 `alias`，拿回來的是別的名字，`cd` 過去落在別處。
        // `--project` 沒有「你給的拼法」可依，那時纔退回真路徑。
        //
        // Warning: **要在搜之前算好**：邊搜邊印，第一條命中來的時候
        // 路徑就得印得出來了。`search().root` 那時還沒填——它是走完纔填的，所以
        // `--project` 這一支自己先問一次 `project_root()`。
        //
        // Without `--project` the search runs from `at`, whether or not a place
        // was named: from a subdirectory with none named, hits joined to the
        // project root would print as files that do not exist.
        let root = match g.project {
            false => at.clone(),
            true => editor.project_root(),
        };
        // Warning: **讀的人半路走了不算出錯。** `ye --grep 霜 | head -2` 關掉管道那一頭，
        // 而 Rust 的 `println!` 遇上 EPIPE 是 **panic**——六千條命中的時候它當場吐
        // 一段堆棧。每一個 Unix 工具在這裏都是安安靜靜地收攤。它還**當場收**：
        // 回 `false`，搜索自己停下，不接着走完整棵樹。
        let mut quit: Option<ExitCode> = None;
        // **走查走到哪了，寫在 stderr 上**（§5.101），不讓人對着一個閃爍的光標
        // 乾等：一個 `-uu` 開着的資料夾可以有二十多萬個檔，頭 30 秒一行都不印。
        //
        // Warning: **只在 stderr 是終端機的時候畫**，而且一個字節都不進 stdout：
        // `ye -G x > out.txt` 和 `ye -G x | head` 要和不畫的時候逐字節相同。
        // 一支筆兩個人用（`pen`）：命中那一下先把這一行抹掉再印，不然半行進度
        // 會跟結果擠在同一行上。
        let telling = std::io::stderr().is_terminal();
        let pen = std::sync::Arc::new(std::sync::Mutex::new(()));
        let ticking = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(telling));
        let ticker = telling.then(|| {
            let cell = editor.search_progress_cell();
            let pen = std::sync::Arc::clone(&pen);
            let going = std::sync::Arc::clone(&ticking);
            std::thread::spawn(move || {
                // 四分之一秒一次：看得出在動，又不是每個檔重畫一遍。
                while going.load(std::sync::atomic::Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    if !going.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let at = cell.at();
                    if at.is_empty() {
                        continue;
                    }
                    // Warning: **一行要裝得下，不然原地重寫就不成立**。超過終端機
                    // 寬度的那一行自己折到下一行去，於是 `\r` 回到的是**折出來
                    // 那一截**的行首，`\x1b[2K` 擦掉的也只有那一截——屏幕上就
                    // 攢出一長串「747 files searched, searching
                    // .pixi/…2703 files searched, searching .pixi/…」。
                    //
                    // 路徑從左邊摺，留住檔名：那是「走到哪了」裏唯一認得出來的
                    // 一半，和面板裏那一行同一個規矩。
                    let wide = yumete_tui::terminal_width().unwrap_or(80).saturating_sub(1);
                    let bare = yumete_core::say!("search.progress", cell.looked(), "");
                    let room = wide.saturating_sub(bare.chars().count());
                    let said = yumete_core::say!(
                        "search.progress",
                        cell.looked(),
                        yumete_tui::elide_head(&at, room.max(8))
                    );
                    let _guard = pen.lock();
                    eprint!("\r\x1b[2K{}", yumete_tui::elide(&said, wide));
                    let _ = std::io::Write::flush(&mut std::io::stderr());
                }
            })
        });
        let wipe = |pen: &std::sync::Mutex<()>| {
            if telling {
                let _guard = pen.lock();
                eprint!("\r\x1b[2K");
                let _ = std::io::Write::flush(&mut std::io::stderr());
            }
        };
        {
            let mut put = |hit: &yumete_core::search_panel::Hit| -> bool {
                let Some(file) = hit.file.as_ref() else { return true };
                // 這一行要進 stdout 了，先把進度那一行抹乾淨。
                wipe(&pen);
                // **印得出來的路徑是相對於你站的地方的**，所以「搜了哪裏」一眼看得
                // 出：`--project` 爬上去過的話，印出來就會帶 `../`。
                let shown = pathdiff(&root.join(file), &cwd);
                // **命中那幾個字自己染**：`mark` 說它們落在摘錄的哪一段（按字計）。
                let marked: String = {
                    let chars: Vec<char> = hit.excerpt.chars().collect();
                    let cut = |a: usize, b: usize| -> String {
                        chars
                            .get(a.min(chars.len())..b.min(chars.len()))
                            .unwrap_or(&[])
                            .iter()
                            .collect()
                    };
                    format!(
                        "{}{}{}",
                        cut(0, hit.mark.start),
                        ink.hit(&cut(hit.mark.start, hit.mark.end)),
                        cut(hit.mark.end, chars.len())
                    )
                };
                let name = shown.display().to_string();
                let mut rows: Vec<String> = Vec::with_capacity(3);
                let place = format!(
                    "{}:{}",
                    ink.number(&(hit.line + 1).to_string()),
                    ink.number(&(hit.column + 1).to_string())
                );
                if grouped {
                    if heading_shown.as_deref() != Some(name.as_str()) {
                        if heading_shown.is_some() {
                            rows.push(String::new());
                        }
                        rows.push(ink.path(&name));
                        heading_shown = Some(name);
                    }
                    rows.push(format!("{place}:{marked}"));
                } else {
                    rows.push(format!("{}:{place}:{marked}", ink.path(&name)));
                }
                for row in rows {
                    match writeln!(sink, "{row}") {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {
                            quit = Some(ExitCode::SUCCESS);
                            return false;
                        }
                        Err(e) => {
                            eprintln!("yumete: --grep: {e}");
                            quit = Some(ExitCode::from(2));
                            return false;
                        }
                    }
                }
                found += 1;
                true
            };
            editor.run_the_search_into(&mut put);
        }
        ticking.store(false, std::sync::atomic::Ordering::Relaxed);
        if let Some(one) = ticker {
            let _ = one.join();
        }
        wipe(&pen);
        if let Some(code) = quit {
            return code;
        }
        // **問題說不通要在印完之後纔問得準**：式子編不過的時候一處都印不出來，
        // 而這兩句問的是跑完之後的那幾格。
        if let Some(code) = the_question_will_not_parse(&editor, "--grep") {
            return code;
        }
        incomplete |= what_was_not_looked_at(&editor, "--grep");
    }
    match (found, incomplete) {
        // 一處都沒有、而且確實沒看全——「沒找到」在這裏是假話。
        (0, true) => ExitCode::from(2),
        (0, false) => ExitCode::from(1),
        _ => ExitCode::SUCCESS,
    }
}

/// **`ye --files`**：名字配得上的檔，一行一個，最配的在前。
///
/// **走檔是 fd 那一半，配名字是 fzf 那一半**（子序列模糊、最配的在前），而它認拼音：
/// `ye --files jia` 找得到 `甲.md`。說成 `fd | fzf -f` 最準——fd 自己是拿正則或 glob
/// 去配名字、不排序的。
///
/// Warning: **匹配器是挑選器那一個**（`Editor::files_matching`），所以這裏和編輯器裏
/// `空格 f` 打同樣幾個字母永遠是同一份答案。
fn run_files(pattern: &str, where_: &[String], g: &Grep) -> ExitCode {
    let ink = Ink(g.colour.unwrap_or_else(|| std::io::stdout().is_terminal()));
    let cwd = std::env::current_dir().unwrap_or_default();
    let roots = match places("--files", where_, &cwd) {
        Ok(roots) => roots,
        Err(code) => return code,
    };
    let mut sink = std::io::stdout().lock();
    let mut printed = 0usize;
    for (at, only) in roots {
        let mut editor = Editor::new();
        editor.set_root(&at);
        let root = match g.project {
            true => editor.project_root(),
            false => at,
        };
        // 同 `run_grep`：給了拼法就照拼法印。
        let shown_root = match (g.project, !where_.is_empty()) {
            (false, true) => root.clone(),
            _ => root.clone(),
        };
        // **走檔那三個開關真的生效**：寫死 `Sieve::default()` 的話，
        // `--hidden`/`--glob=`/`--exclude=` 全是死的。
        let sieve = yumete_core::editor::Sieve {
            hidden: g.hidden,
            ignored: g.ignored,
            include: match &only {
                Some(name) => name.clone(),
                None => g.include.clone(),
            },
            exclude: g.exclude.clone(),
            // 管道那一邊沒有畫面要護：走查不封頂，大檔也不跳過。
            uncapped: true,
        };
        for name in editor.files_matching(&root, pattern, &sieve) {
            let shown = pathdiff(&shown_root.join(&name), &cwd);
            match writeln!(sink, "{}", ink.path(&shown.display().to_string())) {
                Ok(()) => printed += 1,
                Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => return ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("yumete: --files: {e}");
                    return ExitCode::from(2);
                }
            }
        }
    }
    match printed {
        0 => ExitCode::from(1),
        _ => ExitCode::SUCCESS,
    }
}

/// **管道那一邊的顏色**。
///
/// 照 rg 的缺省配色，因為肌肉記憶和眼睛的習慣都在那兒：路徑洋紅、行號綠、命中的
/// 那幾個字紅而且粗。`auto` 的判準也和它一樣——**接着終端機就染，進管道就不染**，
/// 不然 `| cut -d:` 拿到的第一欄裏裹着轉義序列。
struct Ink(bool);

impl Ink {
    fn path(&self, text: &str) -> String {
        self.wrap("35", text)
    }
    fn number(&self, text: &str) -> String {
        self.wrap("32", text)
    }
    fn hit(&self, text: &str) -> String {
        self.wrap("1;31", text)
    }
    fn wrap(&self, how: &str, text: &str) -> String {
        match self.0 {
            true => format!("\u{1b}[{how}m{text}\u{1b}[0m"),
            false => text.to_string(),
        }
    }
}

/// `full` 相對於 `from` 怎麼寫——走不到就原樣交絕對路徑。
fn pathdiff(full: &std::path::Path, from: &std::path::Path) -> std::path::PathBuf {
    // Warning: **不許 canonicalize 要印的那一個**。不然 `ye --grep alpha alias`
    // 印 `realdir/f.md`——使用者問的是 `alias`，拿回來的是別的名字，`cd` 過去落在別處；連着的目錄指到樹外面的話還會印出一串
    // `../../..`。**問什麼就答什麼。**
    let a = full.to_path_buf();
    let b = std::fs::canonicalize(from).unwrap_or_else(|_| from.to_path_buf());
    let mut ours = a.components().peekable();
    let mut theirs = b.components().peekable();
    // `full` 本身可能是相對的（搜當前目錄的時候就是），那就已經是答案了。
    if a.is_relative() {
        return a;
    }
    while ours.peek().is_some() && ours.peek() == theirs.peek() {
        ours.next();
        theirs.next();
    }
    // Warning: **只有在底下纔寫成相對的**。爬出去的那一種寫成 `../` 固然讓人看見
    // 「它上去過」，可從一個深目錄搜 `~` 印出來的是七層
    // `../../../..`——那不是提示，是噪音。rg 在這裏印的是你給它的那個路徑，所以
    // 不在底下就原樣交絕對路徑：一眼看得出搜到了別處去。
    match theirs.next().is_none() {
        true => ours.collect(),
        false => full.to_path_buf(),
    }
}

/// `WIDTHxHEIGHT`, for `--shot`. Anything unreadable is the default page.
/// `WxH` for `--shot`, or why it is not that.
///
/// **It refuses rather than falls back.** Were each of the three steps below
/// to produce the default silently, `--shot=40,10` would draw a 100×30 frame
/// and say nothing, exit code and all. That is a bad trade for a diagnostic
/// tool: a picture that is quietly of the wrong thing is worse than no
/// picture, and every terminal-size finding drawn from it is wasted (#389).
///
/// A comma is taken as well as an `x`, because it is what everyone tries first
/// — and the whole list is [`yumete_core::command::BETWEEN_TWO_NUMBERS`],
/// shared with `:table`, so the two cannot drift apart again.
fn parse_size(text: &str) -> Result<(u16, u16), String> {
    let text = text.trim();
    let Some((w, h)) = text.split_once(yumete_core::command::BETWEEN_TWO_NUMBERS) else {
        return Err(format!(
            "--shot wants a size like 100x30, not {text:?} (`x`, `X`, `×`, `*` or `,` between them)"
        ));
    };
    // Warning: **Both ends are refused.** Zero is not a small terminal, it is
    // no terminal: `--shot=100x0` panics in the renderer (`index outside of
    // buffer: the area is Rect { width: 100, height: 0 }`) and `--shot=0x30`
    // subtracts past zero drawing a menu. And `u16::MAX` is not a size either
    // — `--shot=20000x20000` allocates **56 GB** before it gets anywhere, and
    // `65535x65535` never comes back. A real terminal cannot reach `MAX_CELLS`;
    // a typo can.
    const MAX_CELLS: u32 = 2_000;
    let read = |part: &str, which: &str| -> Result<u16, String> {
        let part = part.trim();
        // Two different complaints, because they are two different mistakes:
        // `40x` is a typo, `40x999999` is a number nobody meant.
        match part.parse::<u32>() {
            Err(_) => Err(format!("--shot: {which} is not a number: {part:?}")),
            Ok(0) => Err(format!("--shot: {which} is 0, and nothing can be drawn in it")),
            Ok(n) if n > MAX_CELLS => Err(format!(
                "--shot: {which} is {n}, and a terminal is at most {MAX_CELLS} cells across"
            )),
            Ok(n) => Ok(n as u16),
        }
    };
    Ok((read(w, "the width")?, read(h, "the height")?))
}


/// Load a scheme's 碼表 at startup, for a config that asked for one.
fn switch_scheme_at_startup(
    ime: &mut ImeSession,
    wanted: Scheme,
    (page_size, (modes, mode)): (usize, &(Vec<yumete_ime::AnnotationMode>, String)),
) -> String {
    let mut full = ImeSession::from_default_dirs(wanted);
    // The first installed scheme, not 靈明: on a build that ships only 冰雪
    // there is no 靈明 to retreat to.
    let fallback = Scheme::first();
    if !full.available() && wanted != fallback {
        full = ImeSession::from_default_dirs(fallback);
    }
    full.set_page_size(page_size);
    full.set_annotation_modes(modes);
    full.set_annotation(Some(mode.as_str()).filter(|m| *m != "off"));
    let name = full.scheme_name().to_string();
    let ok = full.available();
    *ime = full;
    if ok {
        yumete_core::say!("cli.scheme", name)
    } else {
        yumete_core::say!("cli.scheme-table-not-installed", name)
    }
}

fn print_help() {
    // **What is installed, not what was compiled in** (#169). A `--help` run
    // stops before the launch reaches the scan, so the scan happens here — it
    // is idempotent, and the reader who runs `--help` to find out what to pass
    // `:yume-scheme` is asking exactly this question. The config's own
    // `data_dirs` are read first for the same reason: a scheme installed
    // somewhere only the config knows about is still installed.
    let (config, _) = yumete_config::Config::load_reporting();
    if !config.ime.data_dirs.is_empty() {
        yumete_config::set_data_dirs(config.ime.data_dirs.clone());
    }
    yumete_ime::discover(&yumete_config::data_search_dirs());
    let schemes: String = yumete_ime::Scheme::all()
        .iter()
        .map(|s| s.tag())
        .collect::<Vec<_>>()
        .join(" ");
    println!(
        "yumete {VERSION} — a CJK-aware, Helix-like terminal editor with a built-in Yume IME.
Documentation: https://yumete.shurufa.app/

USAGE:
    yumete [FILE]...
    COMMAND | yumete -
    COMMAND | yumete --pager

ARGS:
    FILE    One or more files to open. Each is loaded into its own buffer;
            a file that does not yet exist opens an empty buffer bound to it.
            With no FILE, an empty scratch buffer; --resume (or `[editor]
            session = true`) opens again what was open last time in this
            directory, each at the line it was left on.
    -       Read standard input to its end and open it as one buffer with no
            name, changed and not yet written, as vim does: :w NAME writes
            it. A file named `-` opens as ./-. With no FILE, text piped in
            is opened this way without the `-`, as helix and Neovim open
            it: COMMAND | ye. The pairs man sends for bold and underline
            (a letter, a backspace, the letter again) come in as the letter.

OPTIONS:
        --table      Read the file as a grid. A datapackage.json beside it names
                     the columns; without one, the file's own header row does.
                     A grid is always horizontal, so this overrides --vertical.
        --vertical   Lay the text out vertically for this run (縱書), overriding
                     the config. --horizontal forces the ordinary layout.
    -R, --readonly   Open locked: nothing this run opens can be typed into.
                     `:readonly off` unlocks the one you are looking at.
        --pager      Read what is piped in, or the files named, read-only,
                     and q leaves at once; everything else moves, searches
                     and scrolls as in the editor. The input's colours and
                     man's bold and underline are drawn as it sets them, in
                     the terminal's own palette. A long input is shown while
                     it arrives, up to its first 32 MB. Not to a terminal,
                     the input goes through unchanged. GIT_PAGER='ye --pager',
                     MANPAGER='ye --pager'.
    -r, --resume     Reopen the files that were open last time here, each at
                     the line it was left on. `:resume` does it from inside.
        --new        Start on an empty buffer even when `[editor] session` is
                     on.
        --private    Remember nothing from this run, and read nothing from
                     before it: no line to go back to, no recent files or
                     projects, no session. `[editor] remember = false` makes
                     it standing. Recovery copies are still kept.
        --tutor      Open the lesson (the same as `:tutor` inside the editor).
        --lang=LANG  Which language the editor says things in for this run:
                     zht (繁體), zhs (简体) or en. Without it, the locale
                     decides (LC_ALL, LC_MESSAGES, LANG: zh_TW and zh_HK
                     are 繁體, other zh is 简体, anything else English).
                     `[editor] language` in the config is the standing answer, and
                     `:language` switches it without restarting.
        --syntax     Which markup these files are written in: markdown, typst,
                     text, or a code language (python, rust, …). Outranks
                     both the extension and the config.
        --encoding   What these files are written in when it cannot be told:
                     utf-8, gb18030, big5, shift-jis, euc-jp, euc-kr,
                     utf-16le or utf-16be. Remembered for each file, as a
                     choice made inside is.
        --preview    Print a non-interactive preview instead of the editor.
        --import EDITOR
                     Turn another editor's config into yumete's and open it,
                     not yet written: :w writes it. helix: its config.toml,
                     the keys and the settings yumete has. vim, nvim (or neovim): the
                     settings and maps yumete can take for certain. No
                     theme is carried over; pick one with :theme.
                     lazyvim: LazyVim's Space menu, the config the docs site
                     shows, with your own maps and options on top.
                     helix's import runs nothing. vim, nvim and lazyvim start
                     your own editor headless, on a copy of its config in a
                     temporary directory, and read what it set: any code in
                     your config runs there, as each time you open that
                     editor, but nothing of yours is written to. With no
                     config.toml yet the file is config.toml; with one,
                     config.imported.toml beside it. What did not carry over
                     is listed at the end of the file.

SEARCHING FROM THE SHELL:
    -G, --grep PAT   Print every place PAT is, as `file:line:column:text`, and
                     exit — 0 if anything was found, 1 if nothing was, 2 if the
                     question would not parse. The editor never opens.

                     The word goes in its own argument, never stuck to the
                     letter: `-G zhongguo`, not `-Gzhongguo`. That is what
                     lets the short names be strung together — `-GO` can only
                     be read one way.

                     拼音 and 繁簡 are on, which is the whole point:
                     `ye --grep zhongguo` finds 中國 and 中国 both, and no
                     other grep on the machine can. `--chinese=off` turns it
                     off; `glyphs` and `pinyin` take one half each.

                     The text column is sixty characters either side of the
                     match, not the whole line: in Chinese text a line is
                     often a whole paragraph.

                     Searches the current directory, as every shell tool does.
                     Name a directory to search that one instead, or
                     --project to search up to the project root (the nearest
                     .yumete or .git above you).

                     A path is printed the way you spelt it — name a symlinked
                     directory and you get it back under that name. With no
                     directory named, paths are relative to where you stand;
                     anything outside that is printed in full.

                     Several directories may be named, and a FILE may be named
                     instead of a directory.

        --export FMT Write each FILE out as html, typst, epub, docx, csv,
                     tsv or pdf and exit: beside the file with the new extension,
                     or at --out PATH when one file is named. An existing
                     file is written over, as a compiler's would be. The
                     [export] settings of your config apply, as with :export
                     in the editor; csv and tsv take the file's table.

                     The words :export takes go among the files, each over
                     its setting for this run: vertical, horizontal, hanging,
                     no-hanging, ruby-html, no-ruby-html, ruby-typst,
                     no-ruby-typst, ruby-markdown, no-ruby-markdown, turn,
                     jlreq, page=A5 (or page=130x184) and font=Songti, or
                     font='\"Songti SC\", serif' for a list with a space or
                     a comma in it, quoted whole. A file with no extension
                     is written ./name.

                         ye --export epub vertical jlreq page=A5 book.md

                     pdf needs the `typst` compiler on the PATH (brew install
                     typst). A .typ file is compiled as it is, #include and
                     images resolved from its own folder; Markdown goes
                     through the editor's Typst export first.
        --out PATH   Where --export writes, when one file is named.

        --import-word PATH…
                     Convert Word files to Markdown and exit: each .docx or
                     .doc named, and every one in a folder named and the
                     folders under it. Each .md goes beside its source, or
                     under --out DIR in the same tree (one file named:
                     --out may name the .md itself). pandoc reads the file
                     (brew install pandoc); a .doc is made a .docx first by
                     macOS's textutil or by LibreOffice. A heading is a
                     paragraph in one of Word's Heading styles and nothing
                     else, and each Word paragraph stays one. The file's
                     title, author, created and modified, and its name as
                     source, go in front matter. Pictures go in a
                     NAME.assets folder beside the .md. A source is never
                     changed, and an .md already there is left alone
                     unless --overwrite is given.

                     Tracked changes are accepted, and how many there were
                     is said. --original also writes the draft with every
                     change rejected beside the .md, as NAME.original.md,
                     for :diff. Each comment follows the text it covers as
                     %%批註（author，date）：text%%, that text marked ==…==.

        --files PAT  Print every file whose name matches PAT, best first, and
                     exit — fd's walk with fzf's matching (`fd | fzf -f`), and
                     it reads 拼音 too: `ye --files jia` finds 甲.md. Same
                     matcher as Space f inside the editor.

                     Letters and 漢字 mix in one query, which is how a real
                     one is written: `di120` finds 第120章.md, and
                     `juan01/di120` finds exactly that chapter. Files only —
                     a directory is never an answer here, unlike fd. --grep
                     reads a query the same way: `zhongguo很大`, `zhong国` and
                     `中guo` all find 中國很大.

                     --files takes --hidden, --no-ignore, --glob=, --exclude=
                     and --project.
                     The switches that shape a *pattern* belong to --grep, and
                     --files refuses them rather than ignoring them: a name is
                     matched by feel here, and there is no pattern to shape.

    -O, --open       Open the editor on the answer instead of printing it:
                     --grep with --open comes up with the panel already run and
                     the keys on the first hit; --files with --open comes up
                     with the picker open and the query already typed. This is
                     what the search is for: `ye -GO zhongguo`.

                     The two short names are upper case: they say *which
                     question is being asked*, where every switch below only
                     shapes one search. --files has no short name yet.

        --project          Search up to the project root, not here.
        --ignore-case      Case never matters. (Default: a capital in the
        --case-sensitive   pattern is how you ask for case to matter.)
        --word             Whole words only — Latin words; 漢語 has no spaces.
        --regex            Read the pattern as a regular expression.
        --fixed            Read it literally. (The default.)
        --fuzzy            These characters, nearly in a row.
        --chinese=WHICH    off / glyphs (繁簡) / pinyin / both. Default: both.
    -., --hidden       Search the dot-files too.
    -u, --no-ignore    Search what .gitignore and .ignore name too, and into
                       target/ and node_modules/. Two switches, not one: a
                       workspace that keeps its sibling repos out of git is
                       the common reason a search comes back short, and that
                       has nothing to do with dot-files.

                       -u is a ladder, as it is in rg: -u is this switch,
                       -uu is this one and --hidden together. (rg's third
                       rung searches binaries; there is no such rung here —
                       a file with a NUL in its first 1024 bytes is not
                       text.) The spellings are rg's so the habit carries:
                       -. for the dot-files, -u for the ignored ones.
        --glob=G           Only files matching these globs (comma-separated).
        --exclude=G        Never these.
        --color=WHICH      auto (the default: colour on a terminal, plain in a
                           pipe) / always / never. rg's palette, because that
                           is where the eye's habits are: path magenta, line
                           and column green, the match itself bold red.
        --heading          Group the hits under the file they are in, the way
        --no-heading       rg does, with a blank line between files. On a
                           terminal that is the default; in a pipe the default
                           is one self-contained `file:line:column:text` line
                           per hit, so awk and xargs still read it.

                     What --grep and --files say for themselves — refusals,
                     diagnostics — is English, whatever `[editor] language`
                     is set to: it is read by other programs and by whoever is
                     assembling the pipe. `--lang` still wins if you ask.
        --shot[=WxH] Draw one frame — the page exactly as the editor would set
                     it — to standard output and exit. 100x30 by default.
                     `:shot` inside the editor draws the same picture into a
                     file; this is it without opening the editor at all.
                     Nothing an earlier run left is read (history, session,
                     recovery copies), so the same keys draw the same frame.
        --keys=KEYS  Press these before the picture is taken, so a panel that
                     opens on the third keystroke can be looked at:
                     `\\e` Esc, `\\t` Tab, `\\n` Enter, `\\b` Backspace,
                     `\\^x` Control-x, `\\{{home}}` `\\{{end}}` `\\{{pgup}}`
                     `\\{{pgdn}}` `\\{{del}}` `\\{{backtab}}` `\\{{space}}`
                     `\\{{alt-d}}` `\\{{ctrl-w}}`, `\\u\\d\\l\\r` the arrows.
                     Every one of those also has a spelt-out name, so a script
                     need not mix the two styles: `\\{{up}}` `\\{{down}}`
                     `\\{{left}}` `\\{{right}}` `\\{{tab}}` `\\{{enter}}`
                     `\\{{esc}}` `\\{{bs}}`. Shift with an arrow, Home or End
                     is `\\{{shift-left}}` and so on.
                     A name this list does not hold is an error, not a warning.
                     `--keys='::竖排'` opens the command search with that in it.
        --html       With --shot: the frame with its colours, as one
                     self-contained piece of HTML. What a theme is judged on.
        --ansi       With --shot: the page alone, coloured with terminal
                     escapes — no status line, command row or tab bar, so
                     all of WxH is the file. For fzf's preview pane:
                     --preview 'ye --ansi --shot=${{FZF_PREVIEW_COLUMNS}}x${{FZF_PREVIEW_LINES}} {{}}'
        --timing     Print how long each part of starting up took, and exit.
        --health [WHAT]
                     Say what this machine has of what the editor reaches
                     for, and exit: the config file and whether it reads,
                     where the data and the log are, the clipboard, git,
                     typst and pandoc, the input-method tables, and each
                     language's servers and whether they are found. WHAT is
                     clipboard, languages, all (the default) or a language's
                     name. The same as `hx --health`.
    -h, --help       Print this help and exit.
    -V, --version    Print the version and exit.

KEYS (Normal mode, Helix-style):
    3w 10j    a digit prefix repeats the motion or edit that follows
    h j k l   move by grapheme / line (CJK-width aware)
    w b e     next / prev word start, word end (W B E for WORDs)
    gg  ge    goto buffer start / last line (10gg goes to line 10)
    gn  gp    show the next / previous open file
    gf        open the file:line named on this line (`:search-project` results)
    Space     menu: s outline, f files (F from the working directory),
              b buffers, / search, ? commands, n character info (how the
              character under the cursor is written), d diagnostics, y copy,
              t tables, w regions
    C-w       regions: w next, h j k l move, s split, q close, o only,
              e i show or hide the sidebars
    gh gl gs  goto line start / end / first non-blank
    {{ }}       previous / next paragraph — here a paragraph is a logical line
    M a  ' a  name this place / go back to it, across files
    C-o C-i   the jump list: back to where a jump came from, and forward
    f F t T   find a character forward / backward; t T stop in front of it
              (A-. repeats the last one; the table group is Space t)
    H  L      previous / next sentence — 。！？ and the mark that closes after
    J  K      join the lines / keep only the selections a pattern matches
    x  X      select the current line / extend to whole lines
    v  ;  %   Select mode / collapse / select the whole file
    d  c  R   delete / change / replace the selection with the register
    y  p  P   yank / paste after / before
    i  a      insert before / after the selection
    I  A      insert at line start / end
    o  O      open a line below / above
    u  U  .   undo / redo / repeat the last insert (what you typed, as helix does)
    r         write the next key over every character of the selection —
              Chinese too: the panel opens, and what you choose is what the
              selection becomes (a word replaces it rather than filling it)
    \"a        use register a for the next yank / delete / paste
    Q  q      record a macro / play the last one back
    A-;       flip which end of the selection the cursor is on
    C-d C-u   half a page onward / back (down the lines, or across the 縱)
    C-f C-b   a whole page
    gJ        join with the line below, under the vim keys (no space between
              two 全角 characters). `J` is the one in the default keys
    `         letter case: `l lower, `u upper, `` switch
    >  <      indent / unindent the selected lines
    C-a C-x   increment / decrement the number at the cursor
    m         match mode: mm jump to the matching bracket; mi/ma select
              inside/around a pair; ms surround, md delete, mr replace —
              each takes a bracket, and m means the closest pair —
              「」『』（）《》【】〔〕 and the ASCII pairs
    / ? n N   search forward / backward; next / previous match
    g/ g?     find what is selected: jump to it / show it in the other region
    ␣t/ ␣t?   in a table: the same, down its columns (␣t2-10? names them)
    :         command line — Tab cycles the completion, and the list of
              commands appears above it and narrows as you type
              (:w  :w <path>  :q  :q!  :o <path>  :new
              :word  :wq  :count
              :yume-scheme <tag>   {schemes}
              :view-wrap [on|off]  soft-wrap; bare flips it
              :view-wrap-width <n>  a fixed measure; 0 follows the window
              :view-centre [on|off]  a page at a measure stands centred
              :view-scrollbar [on|off]  a column at each window's right
              :view-scrollbar-marks [search|listing|changes|problems] [on|off]  marks on it
              :wq [path]       save (optionally save-as) and quit
              :42  :goto n    put the cursor on a line
              :recover         use or drop a crash-recovery draft
              :buffer  :buffer-next  :buffer-previous  :buffer-close
              :search-project  :outline  across the project / this file's headings
              :export html|typst|epub|docx|csv|tsv   write it out
              :vertical [on|off]        :view-margin [never|dense|loose|always]
              :yume-annotation  the annotation beside candidates:
                              off, next, or a mode (multi, double)
              :yume-where     the six places 碼表 and 字料 are looked
                              for, and what each one holds
              :ruby       edit the reading at the cursor, or annotate the
                          selection — opens Ruby mode in the status line
              :s/re/new/[ginfc]  regex; $1 captures, \\r a line break. The delimiter
                          is whatever follows the s (:s#a/b#c#); ranges are
                          :%s :1-40s :1,5,9s :.-$s; flags g i, f is literal,
                          c asks at each match, and n counts only
              :replace [<folder>]  the search panel with a replace row
              :write-all       save every file that changed
              :indent off|basic|full|<n>   first-line indent — a Chinese
                          paragraph's mark; full also folds the blank line
              :view-pages-horizontal 1–4  pages side by side, the text running on
              :view-pages-vertical 1–4    段組: pages one above the other
              :word-list-reload   reread this project's word list and the global one
              :word-habit      口頭禪: what this one says far more than ordinary text does
              :table <rows>x<cols>   an empty table, the first row its headings
              :table-render off|basic|window how much of a grid is drawn
              :table-check     look the whole over: repeated row names, parts
                          no row has, rows whose column count is wrong
              :table-jump <char>  the row a table names by that character
              :ruby-render off|basic|full   full lays the readings out,
                          basic keeps the markup on the page and still counts
                          a reading as no 字, off is the source
              :ruby-html on|off   :ruby-typst on|off   which is drawn)

In Insert mode C-w takes back a word and C-u the line. The `:` and `/` prompts
are editable: arrows, Home/End, C-w, C-u, and Up/Down through what you typed
before.

Ruby mode (`:ruby`) edits the *reading*, which with readings laid out is not on
screen to move the cursor into. It opens on the group under the cursor with its
current reading loaded, or on the selection with an empty one; Enter writes it,
an empty reading takes the annotation off, Esc leaves it alone. A reading split
by `|` into as many parts as the base has characters annotates each character
separately — `hàn|zì` over 漢字 — while `hàn zì` stays one reading over the word.

Laid out vertically, text runs top to bottom in 縱 that stack from the right
edge leftward, wrapping at whatever the window allows (`zong_length`). h j k l keep their
screen meaning: j and k read down and up a 縱, h and l step to the 縱 on the
left and on the right. CJK punctuation is drawn in its vertical form; the file
on disk is unchanged.

In Insert mode, type to insert; Esc returns to Normal. With the input method on
(:yume, or Space z z), Insert mode composes 漢字: 靈明 and 星陳 are built in,
other schemes need the Yume data. Type a code to see candidates, Space or 1–9
to select, -/= to page, Backspace to edit, Esc to cancel; tap Shift to switch
中/ABC (needs the Kitty keyboard protocol; otherwise [editor] language_key,
C-\\ by default)."
    );
}

/// Print a status line and the contents of the active buffer, with line numbers
/// — or, in vertical layout, the page as it would be drawn.
fn preview(editor: &Editor, config: &yumete_config::Config) {
    let buf = editor.current_buffer();
    let modified = if buf.is_modified() { " [+]" } else { "" };
    let extra = if editor.buffer_count() > 1 {
        yumete_core::say!("cli.preview-buffers", editor.buffer_count())
    } else {
        String::new()
    };

    // Written through a locked handle rather than `println!`, which *panics*
    // when the reader goes away: `yumete --preview 稿.md | less`, then `q`, would
    // print a Rust backtrace. `?` here means "the pipe closed", and the only
    // right answer to that is to stop.
    let mut out = io::stdout().lock();

    // Status line.
    let _ = (|| -> io::Result<()> {
        // The text's lines, not the empty one after its last line ending
        // (a three-line file is three lines, not four).
        let lines = {
            let rope = buf.rope();
            let ends = rope.len_chars() > 0 && rope.char(rope.len_chars() - 1) == '\n';
            buf.line_count() - usize::from(ends && buf.line_count() > 1)
        };
        writeln!(
            out,
            "{}",
            yumete_core::say!("cli.preview-heading", buf.display_name(), modified, lines, buf.char_count(), extra)
        )?;

        // A recovery draft is the one thing a reader must be told about before
        // they trust what follows (Feature #79).
        if buf.recovered_draft().is_some() {
            writeln!(
                out,
                "!! a newer draft was recovered — :recover to load it in the editor"
            )?;
        }

        if buf.char_count() == 0 {
            writeln!(out, "(empty buffer)")?;
            return Ok(());
        }

        // Vertical layout (Feature #61): print the page itself. Line numbers
        // would mean nothing here — the reading order is what there is to look
        // at.
        if editor.layout() == Layout::Vertical {
            let hidden = |line: usize| editor.markup_hidden_on_line(line);
            let folded = |line: usize| editor.line_is_folded(line);
            let drawn = |line: usize| editor.drawn_runs_on_line(line);
            let turned = |line: usize| editor.line_is_table_row(line);
            let grid = editor.grid_with(&hidden, &folded, &drawn, &turned);
            for line in yumete_core::zong::render_page(buf.rope(), grid, config.editor.zong_gap) {
                writeln!(out, "{line}")?;
            }
            return Ok(());
        }
        write_wrapped(&mut out, buf, config)
    })();
}

/// Print the buffer as numbered, soft-wrapped rows.
fn write_wrapped(
    out: &mut impl Write,
    buf: &yumete_core::Buffer,
    config: &yumete_config::Config,
) -> io::Result<()> {
    // ropey counts a trailing "\n" as starting an extra empty line; don't print
    // that phantom final line in the preview.
    let text = buf.text();
    let mut count = buf.line_count();
    if text.ends_with('\n') {
        count -= 1;
    }

    // The gutter is sized from the buffer's own line count, the way the editor
    // sizes it, so the preview wraps at the width the editor would.
    let width = buf.line_count().max(1).to_string().len();
    // ` │ ` between the number and the text, against the editor's single space.
    let gutter = width + 3;
    let wrap = if config.editor.soft_wrap {
        terminal_width().saturating_sub(gutter)
    } else {
        usize::MAX / 2
    }
    .max(yumete_core::wrap::MIN_WRAP_WIDTH);
    for i in 0..count {
        let Some(line) = buf.line(i) else { continue };
        let chars: Vec<char> = line.chars().collect();
        for (row, (start, end)) in yumete_core::wrap::line_rows(&line, wrap)
            .into_iter()
            .enumerate()
        {
            let text: String = chars[start..end].iter().collect();
            // The number labels the paragraph, so only its first row carries one.
            if row == 0 {
                writeln!(out, "{:>width$} │ {text}", i + 1, width = width)?;
            } else {
                writeln!(out, "{:>width$} │ {text}", "", width = width)?;
            }
        }
    }
    Ok(())
}

/// How wide the preview wraps at: the terminal, or the 80 columns a terminal
/// has had since the punched card when there is none to ask — a pipe into
/// `less`, or output redirected to a file.
fn terminal_width() -> usize {
    yumete_tui::terminal_width().unwrap_or(80)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **`--keys` 在兩個鍵之間要補上主循環那一幀**，否則走磁碟的名單走不動。
    ///
    /// 不補的話 `--keys='␣/霜\n66jjjj'` 在工作路徑那一檔只走得到眼前這一份自己
    /// 的那幾處，往後按多少下 `j` 都不動。核心裏同一串鍵走得好好的——差的是這支
    /// 工具：那一趟搜索是欠着的，整串鍵都餵在它還清之前，每一個 `j` 走的就都是
    /// 本文件那一檔的舊名單。
    #[test]
    fn keys_pressed_offscreen_wait_for_the_search_the_way_a_frame_would() {
        let dir = std::env::temp_dir().join(format!("yumete-press-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("卷一")).unwrap();
        std::fs::write(dir.join(".yumete"), "").unwrap();
        std::fs::write(dir.join("甲.md"), "霜一\n霜二\n").unwrap();
        std::fs::write(dir.join("卷一/乙.md"), "霜三\n").unwrap();

        let config = yumete_config::Config::default();
        let mut ime = ImeSession::empty(yumete_ime::Scheme::LINGMING);
        let mut editor = Editor::new();
        editor.set_root(&dir);
        editor.open_file(dir.join("甲.md")).unwrap();

        // 開面板、打一個字、Enter，再把範圍轉到工作路徑，然後一路往下走。
        // `6` 兩下是 本文件 → 緩衝區 → 工作路徑；`j` 四下到名單，再四下走到底。
        press(&mut editor, "\\{space}/霜\\n66jjjjjjjj", &config, &mut ime, Some(&mut yumete_tui::Offscreen::new(100, 30)));

        assert_eq!(
            editor.current_buffer().display_name(),
            "乙.md",
            "走到別的檔上去了——走不到就是這支工具落後了一幀"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **A size it cannot read is a refusal, not a default** (#389).
    ///
    /// No step of this falls back: an unrecognised separator, a width that is
    /// not a number, a height that is not a number. Otherwise `--shot=40,10`
    /// would draw 100×30 and say nothing — and a picture quietly of the wrong
    /// thing is worse for a diagnostic tool than no picture at all.
    #[test]
    fn a_shot_size_is_read_or_refused_never_guessed() {
        assert_eq!(parse_size("40x10"), Ok((40, 10)));
        assert_eq!(parse_size("40X10"), Ok((40, 10)));
        assert_eq!(parse_size("40*10"), Ok((40, 10)));
        // A comma, because it is what everyone tries first — and what the
        // review's own instructions told six people to type.
        assert_eq!(parse_size("40,10"), Ok((40, 10)));
        assert_eq!(parse_size(" 40 x 10 "), Ok((40, 10)));

        // Refusals, and each one says which half is wrong.
        for bad in ["", "abc", "40", "x", "40x", "x10"] {
            assert!(parse_size(bad).is_err(), "{bad:?} should be refused");
        }
        // `split_once` takes the first separator, so the rest is the height —
        // and `10x2` is not a height.
        assert!(parse_size("40x10x2").is_err());
        let too_wide = parse_size("999999x1").unwrap_err();
        assert!(too_wide.contains("2000"), "{too_wide}");
        assert!(parse_size("40xzz").unwrap_err().contains("the height"));
        assert!(parse_size("zzx10").unwrap_err().contains("the width"));

        // **Zero is refused at both ends.** `--shot=100x0` panicked in the
        // renderer and `--shot=0x30` subtracted past zero drawing a menu;
        // neither is a terminal a reader can have, but both are a typo away.
        assert!(parse_size("100x0").unwrap_err().contains("the height"));
        assert!(parse_size("0x30").unwrap_err().contains("the width"));
        // And so is a size that is a memory bill rather than a screen:
        // `20000x20000` reached 56 GB before it drew anything.
        assert!(parse_size("20000x20000").is_err());
        assert!(parse_size("65535x65535").is_err());
        // The ceiling is generous — wider than any terminal, well short of
        // a number nobody meant.
        assert_eq!(parse_size("2000x2000"), Ok((2000, 2000)));
    }
}
