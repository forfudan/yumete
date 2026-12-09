//! **哪幾行跟 git 那一份不一樣**（#55，#298 的第三步）。
//!
//! 行號旁邊那一格從一開始就是留給改動條的（`GUTTER_AIR`，「這個位置現在先空着，
//! 免得功能落地那天整頁的版心挪一格」）。這個模組答的就是那一格要塗什麼色：
//! 每一行是**新添**、**改過**，還是它上面**剪掉**了幾行。
//!
//! ## 為什麼是喊 `git`，不是引一個 git 庫
//!
//! `gix` 與 `git2` 都是一整條供應鏈——`git2` 底下是 libgit2 的 C 代碼，`gix` 是
//! 幾十個 crate。這個編輯器現在的依賴一隻手數得完（`local/development.md` §6442
//! 為了「自動更新」拒過同一件事：「不要為它引一條網絡供應鏈……它要做的事 `curl`
//! 和 `unzip` 已經會了」）。這裏要的東西比那個還小：**一串 `@@ -a,b +c,d @@`**。
//! 而且喊 `git` 有一個庫給不了的好處——使用者的 `.gitattributes`、`core.autocrlf`、
//! 子模組、worktree、`GIT_DIR`，全是 git 自己的答案，抄一份只會抄出第二種答案。
//!
//! 代價是一個子進程。所以**它一趟都不許落在畫面那條路上**：只在開檔、存檔，
//! 和 `:view-diff` (on) 那一刻算一次，答案按 buffer 存着（[`crate::editor::Editor`]
//! 那一份快取連着算它時的 revision，revision 沒動就不再喊第二次）。
//!
//! ## 跟誰比
//!
//! `HEAD`，不是索引。要問的是「這一章這次坐下來動了哪裏」，而 `git add` 過
//! 的段落照樣是這次動過的。helix 也是跟 HEAD 的那一份 blob 比。
//!
//! Warning: **算的是磁碟上那一份**，所以還沒存的改動要到下一次 `:w` 纔進來。買到的是
//! 「一鍵一個子進程」永遠不會發生。buffer 跟磁碟之間的逐行差是 #298 的第二步，
//! 另算。

use std::ops::Range;
use std::path::{Path, PathBuf};

mod filters;
pub use filters::{let_filters_run, own_filters, OwnFilters};

/// **What every `git diff` the editor runs is told**: the two sides are
/// compared by git itself and never handed to a program the settings name
/// (`diff.external`, `diff.<driver>.command`, `diff.<driver>.textconv`),
/// and a submodule is compared by the commit it stands on alone. Looking
/// inside one would run git there under the submodule's own settings, its
/// filters with them.
const PLAIN_DIFF: [&str; 3] = [
    "--no-ext-diff",
    "--no-textconv",
    "--ignore-submodules=dirty",
];

/// 一段行的來歷。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Change {
    /// 這幾行是新添的。
    #[default]
    Added,
    /// 這幾行改過。
    Changed,
    /// 這一行**上面**剪掉了幾行——剪口在它和上一行之間。
    CutAbove,
    /// 剪口在檔尾：最後一行**下面**剪掉了幾行。
    CutBelow,
}

impl Change {
    /// 剪口沒有自己的行，畫法跟另外兩種不一樣。
    pub fn is_cut(self) -> bool {
        matches!(self, Change::CutAbove | Change::CutBelow)
    }
}

/// 一個檔案跟 `HEAD` 那一份的逐行差。
///
/// 存的是**區間**不是逐行：新開一個檔是一條 `@@ -0,0 +1,20000 @@`，逐行存就是兩萬
/// 條記錄，而它本來只是一句話。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// 按起點排好、互不重疊。
    runs: Vec<Run>,
}

/// 一段改動：它佔新檔的哪幾行、是哪一種、以及 `HEAD` 那一份原來寫的是什麼。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Run {
    /// 新檔這一側的行（0 起算）。剪口那兩種佔一行，是記號不是內容。
    pub at: Range<usize>,
    pub how: Change,
    /// **改之前這裏寫的是什麼**。
    ///
    /// `parse` 不只讀 `@@` 那一行、不扔 `-` 那幾行——畫行號槽只要知道「這幾
    /// 行動過」，而「改之前長什麼樣」要的正是 `-` 那一半。純添的那一段是空的
    /// （本來就沒有舊文本）。
    pub was: Vec<String>,
    /// **`was` 那幾行在 `HEAD` 裏從第幾行起**（1 起算；沒有舊文本時是 0）。
    ///
    /// 行內 diff 給「刪掉的」那幾行標號要它——那幾行在現在這份檔裏沒有行號，
    /// 而讀者要認出「原來第 2341 行寫的是什麼」。
    pub was_at: usize,
}

impl Changes {
    /// Every run, by where it starts.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// 第 `line` 行（0 起算）的來歷，沒有就是沒動過。
    pub fn at(&self, line: usize) -> Option<Change> {
        self.run_at(line).map(|run| run.how)
    }

    /// **這一行屬於哪一段改動**，連它改之前寫的是什麼一起。
    pub fn run_at(&self, line: usize) -> Option<&Run> {
        // 區間互不重疊且按起點排好，所以「起點 ≤ line 的最後一條」是唯一可能命中的。
        let i = self.runs.partition_point(|run| run.at.start <= line);
        let run = self.runs.get(i.checked_sub(1)?)?;
        run.at.contains(&line).then_some(run)
    }

    /// **下一處/上一處改動的起點行**（`]g`/`[g`）。
    ///
    /// 走的是**段**不是行：`runs` 本來就是按起點排好、互不重疊的段，所以一段五行
    /// 的改動只算一處，按五下不會在它裏面爬。
    ///
    /// 到頭**繞回去**，同 `g/`（「這個詞還在哪裏」那一支）。helix 的 `]g` 到頭就
    /// 不動也不說話；這個倉的規矩是「一個不說話的鍵看起來就是壞的」，而繞回去
    /// 既不用說話也不會讓人以為按壞了。
    pub fn hunk_from(&self, line: usize, forward: bool) -> Option<usize> {
        let starts = || self.runs.iter().map(|run| run.at.start);
        match forward {
            true => starts().find(|&s| s > line).or_else(|| starts().next()),
            false => starts()
                .rfind(|&s| s < line)
                .or_else(|| starts().next_back()),
        }
    }

    /// The first change, or the last (helix's `[G` and `]G`).
    pub fn hunk_at_the_end(&self, last: bool) -> Option<usize> {
        let mut starts = self.runs.iter().map(|run| run.at.start);
        match last {
            true => starts.next_back(),
            false => starts.next(),
        }
    }

    /// 一條都沒有——沒進 git、沒動過，或者 git 不肯回答，這三件事這裏不分。
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// **`HEAD` 裏那一份的正文**，拿來跟緩衝區比。
    ///
    /// 不比**磁碟上那一份**：那樣緩衝區裏剛打的行根本不在比較裏，在一段上面插一行，
    /// 記號還釘在原來的行號上，看着就是「下面那一段的竪綫不見了」。helix 比的是緩衝
    /// 區，這裏跟它一樣。
    ///
    /// Warning: **兩邊都把行尾的 `\r` 去掉**。倉裏開着 `core.autocrlf` 的時候，`HEAD`
    /// 裏存的是 CRLF 而緩衝區是 LF——逐字節比會說**每一行都改過**，整篇亮起來。
    /// 這正是 helix 在同一個檔案上掉進去的坑（`git diff` 自己不會，因為它兩邊都
    /// 過一遍 git 的換行轉換；`--no-index` 不過）。
    /// **`HEAD` 此刻指着哪一個提交**——不喊 git，只讀兩個檔。
    ///
    /// 提交之後檔案一個字節都沒變，變的是 `HEAD`，所以按檔的 mtime 或者 buffer 的
    /// `revision` 判「要不要重算」的那一套看不見它：行號槽上的改動條一直是提交前
    /// 的樣子，直到人手動 `:reload`。要偵測的是 `HEAD`，不是重讀檔案。
    ///
    /// 答的是一個**指紋**，不是提交號：`.git/HEAD` 的內容（分支名，或者 detached
    /// 時就是提交號）加上它指的那個 ref 檔的內容。切分支、提交、rebase、reset
    /// 都動得了這兩者之一。
    ///
    /// Warning: **一個子進程都不生。** 這一支要在每一次停手時問，而 `git rev-parse`
    /// 一次十幾毫秒；讀兩個小檔是微秒級的。倉在哪由 `.git` 往上找，和
    /// `book_root` 同一個走法。
    ///
    /// Warning: **What the repository names is not trusted to be a small
    /// file.** `HEAD` can name any path, and any file can be a pipe that
    /// never answers, a device or a gigabyte: a ref is followed only when it
    /// is a name under `refs/` that climbs nowhere, and every file is read
    /// only when it is a plain file, without waiting, and only so far
    /// ([`small_file`]). Anything else is no mark.
    pub fn head_mark(path: &Path) -> Option<String> {
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mark = dir
            .ancestors()
            .map(|d| d.join(".git"))
            .find(|d| d.exists())?;
        // 工作樹（`git worktree`）的 `.git` 是一個檔，寫着真正的 git 目錄在哪，
        // relative to the folder holding it.
        let git = match mark.is_dir() {
            true => mark,
            false => {
                let said = small_file(&mark, POINTER_MOST)?;
                let at = said.strip_prefix("gitdir:")?.trim();
                mark.parent()?.join(at)
            }
        };
        let head = small_file(&git.join("HEAD"), REF_MOST)?;
        let head = head.trim().to_string();
        // `ref: refs/heads/main` —— 再讀那個 ref 纔知道它此刻是哪一個提交。
        // 讀不到不要緊（packed-refs 裏的分支就讀不到），那時候分支名本身還在，
        // 切分支照樣看得出來；同一條分支上的提交由 `logs/HEAD` 兜住。
        let Some(at) = head.strip_prefix("ref:").map(str::trim) else {
            return Some(head);
        };
        let at = ref_name(at)?;
        // A second work tree keeps its branches in the repository it shares.
        let shared =
            small_file(&git.join("commondir"), POINTER_MOST).map(|said| git.join(said.trim()));
        let now = [Some(&git), shared.as_ref()]
            .into_iter()
            .flatten()
            .find_map(|dir| small_file(&dir.join(at), REF_MOST))
            .unwrap_or_default();
        // reflog 每一次 `HEAD` 動過都追加一行，所以它的長度也是指紋的一部分——
        // packed-refs 底下那個 ref 檔不存在，光靠分支名看不出提交。
        let logged = std::fs::metadata(git.join("logs/HEAD"))
            .map(|m| m.len())
            .unwrap_or(0);
        Some(format!("{head}\u{1}{}\u{1}{logged}", now.trim()))
    }

    pub fn head_text(path: &Path, encoding: &'static crate::encoding::Encoding) -> Option<String> {
        Changes::text_at(path, "HEAD", encoding).ok()
    }

    /// **同一件事，可以問別的提交**——`:git-diff HEAD~3`、`:git-diff v1.0`。
    ///
    /// `Err` 帶着 git 自己那一句話，因為問不出答案有好幾種原因（不在倉裏、這個
    /// 檔還沒提交過、沒有那個提交、機器上沒有 git），而它們要的處置各不相同。
    /// 「什麼都不畫」的那一條路（行號旁的改動條）把它丟掉就是；**開口問的那一條
    /// 路（`:git-diff`）要把它說出來**。
    ///
    /// Warning: **`<提交>:./<檔名>` 那個 `./`** 讓 git 拿**當前目錄**去解析路徑，於是
    /// 呼叫方不必先算出倉根在哪。`current_dir` 是檔案自己那一層——編輯器開着兩個
    /// 倉裏的檔是常事，呼叫者的 cwd 說了不算。
    ///
    /// The committed bytes are read in `encoding`, the buffer's:
    /// a Big5 file read back as UTF-8 marked every line changed. What the
    /// commit holds there that is no file, a submodule's commit or a
    /// folder, is no text ([`blob_at`]).
    pub fn text_at(
        path: &Path,
        commit: &str,
        encoding: &'static crate::encoding::Encoding,
    ) -> Result<String, String> {
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let Some(name) = path.file_name() else {
            return Err(path.display().to_string());
        };
        let mut file = std::ffi::OsString::from("./");
        file.push(name);
        match blob_at(dir, commit, &file) {
            Held::Bytes(bytes) => crate::encoding::read_bytes(&bytes, encoding)
                .ok_or_else(|| crate::say!("encoding.refused", path.display())),
            Held::NoBlob => Err(crate::say!("history.commit-unreadable")),
            // git 的抱怨自己就是最好的說明（「exists on disk, but not in
            // 'HEAD'」「not a git repository」），照搬，別另編一句。
            Held::Refused(why) => Err(why),
        }
    }

    /// **The file as one commit of its own history had it**, with the three
    /// ways there can be no text told apart, since a list of commits shows
    /// each to the reader differently: the commit does not hold the file
    /// (it deleted it), what it holds is no text, or git could not answer
    /// at all.
    ///
    /// **What a commit holds is text when it reads as this file's bytes
    /// read** ([`crate::encoding::read_bytes`]: the file's encoding, then
    /// UTF-8, then whatever the bytes plainly are) **and holds no NUL** —
    /// git's own line between a text and a binary. A picture committed
    /// under the file's name is then never a page of rare characters to
    /// preview, compare or put back.
    ///
    /// 「The commit does not hold the file」 is not read off git's sentence,
    /// which is written in the reader's language: the file could not be read and the
    /// commit itself is there.
    pub fn text_of(
        path: &Path,
        commit: &str,
        encoding: &'static crate::encoding::Encoding,
    ) -> Result<String, NoText> {
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let Some(name) = path.file_name() else {
            return Err(NoText::Git(path.display().to_string()));
        };
        let mut file = std::ffi::OsString::from("./");
        file.push(name);
        let why = match blob_at(dir, commit, &file) {
            Held::Bytes(bytes) => {
                return crate::encoding::read_bytes(&bytes, encoding)
                    .filter(|text| !text.contains('\0'))
                    .ok_or(NoText::Unreadable)
            }
            Held::NoBlob => return Err(NoText::Unreadable),
            Held::Refused(why) => why,
        };
        match Self::holds_commit(dir, commit) {
            true => Err(NoText::Missing),
            false => Err(NoText::Git(why)),
        }
    }

    /// **The same, by the file's path from the repository's top**
    /// (`:git-changed <commit>`): a renamed file is asked for by the name
    /// it had then, and a deleted one whose folder went with it has no
    /// directory left to stand in.
    ///
    /// A commit that is there and does not hold the file is
    /// [`NoText::Missing`], told as [`Self::text_of`] tells it: the file is
    /// new since then.
    pub fn text_in(
        top: &Path,
        name: &str,
        commit: &str,
        encoding: &'static crate::encoding::Encoding,
    ) -> Result<String, NoText> {
        let why = match blob_at(top, commit, std::ffi::OsStr::new(name)) {
            Held::Bytes(bytes) => {
                return crate::encoding::read_bytes(&bytes, encoding).ok_or_else(|| {
                    NoText::Git(crate::say!("encoding.refused", top.join(name).display()))
                })
            }
            Held::NoBlob => return Err(NoText::Unreadable),
            Held::Refused(why) => why,
        };
        match Self::holds_commit(top, commit) {
            true => Err(NoText::Missing),
            false => Err(NoText::Git(why)),
        }
    }

    /// Whether the repository `dir` is in has `commit`, whatever it holds.
    fn holds_commit(dir: &Path, commit: &str) -> bool {
        git(dir)
            .args(["cat-file", "-e", "--end-of-options"])
            .arg(format!("{commit}^{{commit}}"))
            .current_dir(dir)
            .output()
            .is_ok_and(|found| found.status.success())
    }

    /// `HEAD` 那一份與**這一份正文**的逐行差。
    ///
    /// `base` 是 [`Changes::head_text`] 取來的那一份（按 buffer 存住，不必每次
    /// 重取）；`text` 是緩衝區現在的樣子。
    pub fn against(base: &str, text: &str, lines: usize) -> Option<Changes> {
        Self::compared_under(&std::env::temp_dir(), base, text, lines)
    }

    /// [`Changes::against`], with the two texts written to a folder made
    /// under `under`.
    fn compared_under(under: &Path, base: &str, text: &str, lines: usize) -> Option<Changes> {
        // A byte-order mark is not text: the buffer holds none, and a file
        // read from disk with one would otherwise mark line 1 as changed.
        let strip = |s: &str| {
            let s = s.strip_prefix('\u{feff}').unwrap_or(s);
            s.split('\n')
                .map(|l| l.trim_end_matches('\r'))
                .collect::<Vec<_>>()
                .join("\n")
        };
        // **A directory of its own for each call**: one per
        // process let two callers at once — two tests on two threads — write
        // over each other's `head` and delete the directory under the other.
        static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = under.join(format!("yumete-vcs-{}-{call}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let (a, b) = (dir.join("head"), dir.join("now"));
        std::fs::write(&a, strip(base)).ok()?;
        std::fs::write(&b, strip(text)).ok()?;
        // Run from the scratch folder, so no repository's attributes or
        // settings are read for a comparison of two files that are in none.
        // Should the scratch folders lie in a repository after all, its
        // filters are held back as for any other call: asked of the folder
        // they are all made in, so the answer is kept from one call to the
        // next.
        let out = reading_git(under)
            .args(["diff", "--no-color"])
            .args(PLAIN_DIFF)
            .args(["-U0", "--no-index", "--"])
            .arg(&a)
            .arg(&b)
            .current_dir(&dir)
            .output()
            .ok();
        let _ = std::fs::remove_dir_all(&dir);
        let out = out?;
        // Warning: `--no-index` 退出碼 **1 ＝ 兩邊不一樣**，不是錯。只有 2 以上纔是。
        if out.status.code().is_some_and(|c| c > 1) {
            return None;
        }
        Some(Changes::from_diff(
            &String::from_utf8_lossy(&out.stdout),
            lines,
        ))
    }

    /// 喊一次 `git`，把 `path` 跟 `HEAD` 那一份比出來。
    ///
    /// `lines` 是這個檔案現在有幾行，只用來認「剪口在檔尾」那一種。
    ///
    /// `None` ＝ 這個問題問不出答案：不在 git 倉裏、這個倉還沒有第一個提交、
    /// 機器上沒有 git。三種都不是錯，畫面上都是「什麼都不畫」。
    pub fn read(path: &Path, lines: usize) -> Option<Changes> {
        // `git` 認的是「我在哪個目錄」，不是呼叫者的 cwd——編輯器開着兩個倉裏的
        // 檔案是常事。檔名自己單獨傳，免得一個叫 `-x` 的檔被當成旗標。
        let here = Path::new(".");
        let dir = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => here,
        };
        let out = reading_git(dir)
            .args(["diff", "--no-color"])
            .args(PLAIN_DIFF)
            // 要的只有 `@@` 那一行，一行上下文都不要。
            .args(["-U0", "HEAD", "--"])
            .arg(path)
            .current_dir(dir)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(Changes::from_diff(
            &String::from_utf8_lossy(&out.stdout),
            lines,
        ))
    }

    /// `git diff -U0` 的輸出 → 逐行的來歷。
    ///
    /// 跟 [`Changes::read`] 分開，因為這一半**不需要磁碟上有一個 git 倉**，而真
    /// 正會算錯的地方（`+c,0` 那個 `c` 指的是缺口**上面**那一行）全在這一半。
    /// 它也是「另一個來源」進來的門：跟磁碟上那一份比（#298 的第二步）吐的同樣
    /// 是 unified diff，到時候不必為它再開一種結構。
    pub fn from_diff(diff: &str, lines: usize) -> Changes {
        parse(diff, lines)
    }
}

/// How much of `HEAD` or a ref is read: a ref is one object name, `HEAD`
/// one of those or one ref's name.
const REF_MOST: u64 = 512;

/// How much of a file pointing at a git directory is read: one path.
const POINTER_MOST: u64 = 4200;

/// **A small file a repository keeps, or nothing**: read only when it is a
/// plain file, opened so that a pipe or a device put in its place cannot
/// keep the reader waiting, and only when it is no longer than `most`
/// bytes. Text of a file cut short would be some other name.
fn small_file(path: &Path, most: u64) -> Option<String> {
    use std::io::Read;
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = options.open(path).ok()?;
    // What was opened is asked again: the name may have been changed over.
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes).ok()?;
    match bytes.len() as u64 > most {
        true => None,
        false => String::from_utf8(bytes).ok(),
    }
}

/// **`HEAD`'s ref as a path inside the git directory**, when it is a ref's
/// name: under `refs/`, every step a name, none of them `.` or `..`.
fn ref_name(at: &str) -> Option<&Path> {
    let named = at.starts_with("refs/")
        && !at.contains(['\\', '\0'])
        && at.split('/').all(|step| !matches!(step, "" | "." | ".."));
    named.then(|| Path::new(at))
}

/// 一條 `@@ -a,b +c,d @@` 裏用得着的三個數：舊邊幾行、新邊從第幾行起、幾行。
/// 省掉的 `,b` 照 unified diff 的規矩算 1。
fn hunk(header: &str) -> Option<(usize, usize, usize, usize)> {
    let rest = header.strip_prefix("@@ ")?;
    let (spec, _) = rest.split_once(" @@")?;
    let (old, new) = spec.split_once(' ')?;
    let count = |s: &str, sign: char| -> Option<(usize, usize)> {
        let s = s.strip_prefix(sign)?;
        match s.split_once(',') {
            Some((at, n)) => Some((at.parse().ok()?, n.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    // `old_at` 是**這一段在 `HEAD` 裏從第幾行起**（1 起算）。行內 diff 要拿它給
    // 「刪掉的」那幾行標號——那幾行在現在這份檔裏根本沒有行號。
    let (old_at, old_n) = count(old, '-')?;
    let (new_at, new_n) = count(new, '+')?;
    Some((old_at, old_n, new_at, new_n))
}

/// [`Changes::from_diff`] 的本體。
fn parse(diff: &str, lines: usize) -> Changes {
    let mut runs: Vec<Run> = Vec::new();
    // 一段一段地收 `-` 那幾行，和 `runs` 同一個下標。
    let mut was: Vec<Vec<String>> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    let mut seen_a_header = false;
    // How many removed lines the current hunk still owes.
    let mut owed = 0usize;
    for row in diff.lines() {
        if !row.starts_with("@@ ") {
            // Warning: **`---` 是檔頭不是刪掉的行。** `-U0` 的輸出頭上有
            // `--- a/…`，照收就會把它當成原文的第一行。
            //
            // **But only before a hunk**: inside one, a removed
            // line that is itself `---` (a Markdown rule, a front-matter fence)
            // shows as `----`, and skipping it lost that line on restore. A hunk
            // owes exactly its old count of `-` rows; those are taken whatever
            // they start with.
            if seen_a_header && owed > 0 && row.starts_with('-') {
                taken.push(row[1..].to_string());
                owed -= 1;
            }
            continue;
        }
        let header = row;
        if seen_a_header {
            was.push(std::mem::take(&mut taken));
        }
        seen_a_header = true;
        let Some((old_at, old_n, new_at, new_n)) = hunk(header) else {
            // 這一條讀不懂，它收的那幾行也不要——下一條 header 來的時候
            // `was` 會比 `runs` 多一格，所以這裏就把它對齊掉。
            taken.clear();
            seen_a_header = false;
            owed = 0;
            continue;
        };
        owed = old_n;
        // 1 起算 → 0 起算。`+0,n` 不合規矩，但飽和減一句比一個 panic 便宜。
        let from = new_at.saturating_sub(1);
        match (old_n, new_n) {
            // 一行沒去、一行沒來：git 不會寫出這種，寫得出也沒話說。
            (0, 0) => {}
            // 純添。`+c,d` 的 c 是 1 起算的第一條新行。
            (0, _) => runs.push(Run {
                at: from..from + new_n,
                how: Change::Added,
                was: Vec::new(),
                was_at: old_at,
            }),
            // 純刪。Warning: **`+c,0` 的 c 是缺口上面那一行**（1 起算），所以 0 起算
            // 的 `c` 正好是缺口**下面**那一行——剪口畫在它頭上。刪在檔頭時
            // c ＝ 0，0 起算的 0 就是第一行，同一條式子。
            (_, 0) => match new_at >= lines {
                // 刪在檔尾：下面沒有行了，剪口改記在最後一行的腳下。
                true => {
                    if lines > 0 {
                        runs.push(Run {
                            at: lines - 1..lines,
                            how: Change::CutBelow,
                            was: Vec::new(),
                            was_at: old_at,
                        });
                    }
                }
                false => runs.push(Run {
                    at: new_at..new_at + 1,
                    how: Change::CutAbove,
                    was: Vec::new(),
                    was_at: old_at,
                }),
            },
            _ => runs.push(Run {
                at: from..from + new_n,
                how: Change::Changed,
                was: Vec::new(),
                was_at: old_at,
            }),
        }
    }
    // `-U0` 的 hunk 在新檔那一側本來就互不重疊——git 把貼着的改動併成一條。
    // 這兩句是保險：剪口那一條是算出來的，算錯了寧可少畫一格，不許畫出一條
    // 起點倒退的區間讓 `at` 的二分查找答出鬼話。
    // 收尾：最後一條的 `-` 行還在手上。
    if seen_a_header {
        was.push(std::mem::take(&mut taken));
    }
    // **舊文本按它那一條的下標配回去**，要在排序之前——排完下標就不是原來那個了。
    for (run, old) in runs.iter_mut().zip(was) {
        run.was = old;
    }
    runs.sort_by_key(|run| (run.at.start, run.how.is_cut()));
    let mut end = 0usize;
    runs.retain(|run| {
        let keep = run.at.start >= end;
        if keep {
            end = run.at.end;
        }
        keep
    });
    Changes { runs }
}

/// **Where a changed file stands with git**: the colour of its
/// letter in the changed-files picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staging {
    /// Everything changed is in the index: `git commit` takes all of it.
    Staged,
    /// Something is still only in the working tree, or the file is untracked.
    Unstaged,
    /// A merge left it in conflict.
    Conflict,
}

/// One file `git status` reports, by its path from the repository's top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: String,
    /// VS Code's letters, which git's own two columns fold into: `M` modified,
    /// `A` added, `D` deleted, `R` renamed or copied, `U` untracked, `C` in
    /// conflict.
    pub letter: char,
    pub staging: Staging,
    /// The name it had before a rename or copy.
    pub was: Option<String>,
}

/// **Every changed file in the repository holding `dir`**, and that
/// repository's top (`Space g`).
///
/// One `git status` for the whole repository, asked when the picker opens,
/// never while drawing. `None` outside a repository or without git.
pub fn status(dir: &Path) -> Option<(PathBuf, Vec<FileStatus>)> {
    let run = |args: &[&str]| -> Option<Vec<u8>> {
        let out = reading_git(dir)
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .ok()?;
        out.status.success().then_some(out.stdout)
    };
    let top = run(&["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(String::from_utf8_lossy(&top).trim());
    // A submodule is listed when it stands on another commit, and never
    // looked into: see [`PLAIN_DIFF`].
    let raw = run(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignore-submodules=dirty",
    ])?;
    Some((top, parse_status(&raw)))
}

/// `git status --porcelain=v1 -z`, read: `XY path\0`, with a second path
/// after a rename or copy (the old name). `X` is the index, `Y` the working
/// tree.
pub fn parse_status(raw: &[u8]) -> Vec<FileStatus> {
    let mut out = Vec::new();
    let mut fields = raw.split(|&b| b == 0).filter(|f| !f.is_empty());
    while let Some(field) = fields.next() {
        if field.len() < 4 {
            continue;
        }
        let (x, y) = (field[0] as char, field[1] as char);
        let path = String::from_utf8_lossy(&field[3..]).into_owned();
        let was = match matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            true => fields
                .next()
                .map(|f| String::from_utf8_lossy(f).into_owned()),
            false => None,
        };
        let conflict = matches!((x, y), ('D', 'D') | ('A', 'A') | ('U', _) | (_, 'U'));
        let (letter, staging) = match (x, y) {
            ('!', '!') => continue,
            ('?', '?') => ('U', Staging::Unstaged),
            _ if conflict => ('C', Staging::Conflict),
            _ => {
                let staging = match y {
                    ' ' => Staging::Staged,
                    _ => Staging::Unstaged,
                };
                // The working tree's letter when it has one: that is the
                // change still to be dealt with.
                let kind = if y != ' ' { y } else { x };
                let letter = match kind {
                    'A' => 'A',
                    'D' => 'D',
                    'R' | 'C' => 'R',
                    _ => 'M',
                };
                // A new file with more edits on top is still a new file.
                let letter = if x == 'A' && letter == 'M' {
                    'A'
                } else {
                    letter
                };
                (letter, staging)
            }
        };
        out.push(FileStatus {
            path,
            letter,
            staging,
            was,
        });
    }
    out
}

/// **Every file changed since `commit`** in the repository holding `dir`,
/// committed or not, untracked ones too, and that repository's top
/// (`:git-changed <commit>`).
///
/// `git diff <commit>` against the working tree, renames found, and
/// `git ls-files --others` for what git does not track yet, which a diff
/// never shows. `commit` goes to git as typed and must name one commit: a
/// range is refused in git's own words, as are a commit that does not exist
/// and a directory outside a repository.
pub fn changed_since(dir: &Path, commit: &str) -> Result<ChangedSince, String> {
    let run = |at: &Path, args: &[&str]| -> Result<Vec<u8>, String> {
        let out = reading_git(at)
            .arg("-C")
            .arg(at)
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        match out.status.success() {
            true => Ok(out.stdout),
            false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        }
    };
    let top = run(dir, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(String::from_utf8_lossy(&top).trim());
    // `main...` is git's own spelling for **since this branch left main**:
    // the commit both share, so what main did after the split is not counted
    // as this branch's change. The working tree is still the other side.
    let base = match commit
        .strip_suffix("...")
        .filter(|name| !name.is_empty() && !name.contains(".."))
    {
        Some(name) => {
            // Two branches with no commit in common: git exits 1 and says
            // nothing, so the reason is said here.
            let shared =
                run(&top, &["merge-base", "--end-of-options", name, "HEAD"]).map_err(|why| {
                    match why.is_empty() {
                        true => crate::say!("vcs.no-shared-history", name),
                        false => why,
                    }
                })?;
            String::from_utf8_lossy(&shared).trim().to_string()
        }
        None => commit.to_string(),
    };
    let commit = base.as_str();
    let raw = run(
        &top,
        &[
            "diff",
            PLAIN_DIFF[0],
            PLAIN_DIFF[1],
            PLAIN_DIFF[2],
            "--name-status",
            "-z",
            "--find-renames",
            "--end-of-options",
            commit,
            "--",
        ],
    )?;
    // `a..b` is a range to `git diff`; asked for one commit, git says it is
    // not one.
    let one = run(
        &top,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{commit}^{{commit}}"),
        ],
    )?;
    let one = String::from_utf8_lossy(&one).trim().to_string();
    let when = run(
        &top,
        &["show", "-s", "--format=%at", "--end-of-options", &one],
    )?;
    let when = String::from_utf8_lossy(&when).trim().parse().unwrap_or(0);
    let mut files = parse_name_status(&raw);
    let untracked = run(&top, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    for path in untracked.split(|&b| b == 0).filter(|f| !f.is_empty()) {
        let path = String::from_utf8_lossy(path).into_owned();
        if !files.iter().any(|f| f.path == path) {
            files.push(FileStatus {
                path,
                letter: 'U',
                staging: Staging::Unstaged,
                was: None,
            });
        }
    }
    Ok(ChangedSince {
        top,
        base: one,
        when,
        files,
    })
}

/// [`changed_since`]'s answer: the repository's top, the hash of the commit
/// the old texts are read from, when that commit was written (git's author date, in
/// seconds), and the files changed since it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedSince {
    pub top: PathBuf,
    pub base: String,
    pub when: i64,
    pub files: Vec<FileStatus>,
}

/// **A branch or tag name on one of the current branch's commits**, as
/// `git log --decorate` writes it beside the commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefLabel {
    /// The name as git shortens it: `main`, `v0.27.0`, `origin/main`.
    pub name: String,
    /// The commit it stands on: the ref's tip, or — when the tip is not in
    /// the current branch's history — the commit both histories share last,
    /// where the ref's line left this one.
    pub at: String,
    /// `at` is that shared commit rather than the tip.
    pub split: bool,
}

/// **The current branch's commits, newest first, and the names on them**
/// (bare `:git-changed`), with the repository's top.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchLog {
    pub top: PathBuf,
    pub commits: Vec<Commit>,
    pub labels: Vec<RefLabel>,
}

/// **Every commit of the branch checked out, and where every local branch,
/// tag and remote-tracking branch stands against it**, or git's own words
/// for why there is nothing to list (no repository, no commit yet).
///
/// The whole history in one `git log`, since a list cut short cannot be
/// searched; each commit's first line and no more of its message, so a
/// long history is one line a commit to read ([`message_of`] reads a whole
/// message when it is wanted). A ref whose tip is in that history is a name on its tip; one
/// whose tip is not is a name on the commit both histories share last, which
/// is what `git merge-base HEAD <ref>` answers. That commit is found without
/// asking git once per ref: one `git rev-list` lists every commit the
/// diverged refs hold and the current branch does not, with their parents,
/// and each ref's walk down from its tip stops at the commits of this
/// branch it reaches. A ref that reaches none shares no history and has no
/// name on the list. The branch checked out is not a name on its own list.
pub fn branch_log(dir: &Path) -> Result<BranchLog, String> {
    let run = |args: &[&str]| -> Result<Vec<u8>, String> {
        let out = git(dir)
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .map_err(|e| e.to_string())?;
        match out.status.success() {
            true => Ok(out.stdout),
            false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        }
    };
    let top = run(&["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(String::from_utf8_lossy(&top).trim());
    let log = run(&[
        "log",
        "-z",
        "--encoding=UTF-8",
        "--no-color",
        &format!("--format={LOG_FORMAT}"),
        "HEAD",
        "--",
    ])?;
    let commits = parse_log(&log);
    let refs = run(&[
        "for-each-ref",
        "--format=%(HEAD)%1f%(objecttype)%1f%(objectname)%1f%(*objecttype)%1f%(*objectname)%1f%(refname)%1f%(refname:short)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ])?;
    let refs = parse_refs(&refs);
    let here: std::collections::HashMap<&str, usize> = commits
        .iter()
        .enumerate()
        .map(|(i, c)| (c.hash.as_str(), i))
        .collect();
    let apart: Vec<&str> = refs
        .iter()
        .map(|(_, tip)| tip.as_str())
        .filter(|tip| !here.contains_key(tip))
        .collect();
    let mut beyond: std::collections::HashMap<String, Vec<String>> = Default::default();
    if !apart.is_empty() {
        // `^HEAD` rather than `--not HEAD`: past `--end-of-options` every
        // word is a revision.
        let mut args = vec!["rev-list", "--parents", "--end-of-options"];
        args.extend(apart.iter().copied());
        args.extend(["^HEAD", "--"]);
        let raw = run(&args)?;
        for line in String::from_utf8_lossy(&raw).lines() {
            let mut hashes = line.split_whitespace().map(str::to_string);
            if let Some(hash) = hashes.next() {
                beyond.insert(hash, hashes.collect());
            }
        }
    }
    let labels = refs
        .into_iter()
        .filter_map(|(name, tip)| {
            if here.contains_key(tip.as_str()) {
                return Some(RefLabel {
                    name,
                    at: tip,
                    split: false,
                });
            }
            let at = split_point(&tip, &beyond, &here, &commits)?;
            Some(RefLabel {
                name,
                at,
                split: true,
            })
        })
        .collect();
    Ok(BranchLog {
        top,
        commits,
        labels,
    })
}

/// **A commit's whole message**, its trailing blank lines off: what
/// [`branch_log`] leaves unread. `None` when git has no such commit.
pub fn message_of(dir: &Path, hash: &str) -> Option<String> {
    let out = git(dir)
        .arg("-C")
        .arg(dir)
        .args(["log", "-1"])
        .args(["--encoding=UTF-8", "--no-color", "--format=%B"])
        .args(["--end-of-options", hash, "--"])
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// `git for-each-ref`'s lines, read: the name and the commit of every ref
/// but the branch checked out, a remote's `HEAD`, and a tag on something
/// other than a commit.
fn parse_refs(raw: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(raw)
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\u{1f}').collect();
            let [head, kind, object, peeled_kind, peeled, full, short] = f[..] else {
                return None;
            };
            if head == "*" || (full.starts_with("refs/remotes/") && full.ends_with("/HEAD")) {
                return None;
            }
            let tip = match (kind, peeled_kind) {
                ("commit", _) => object,
                (_, "commit") => peeled,
                _ => return None,
            };
            is_hash(tip).then(|| (short.to_string(), tip.to_string()))
        })
        .collect()
}

/// **Where the line of a ref whose tip is not in the current branch left
/// it**: the commits of the branch its walk from `tip` reaches through
/// `beyond` (the commits only the diverged refs hold, each with its
/// parents), less any that is an ancestor of another, and of those the one
/// the branch's log lists first. `None` when the walk reaches none.
fn split_point(
    tip: &str,
    beyond: &std::collections::HashMap<String, Vec<String>>,
    here: &std::collections::HashMap<&str, usize>,
    commits: &[Commit],
) -> Option<String> {
    let mut reached: Vec<usize> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut walk = vec![tip.to_string()];
    while let Some(hash) = walk.pop() {
        if !seen.insert(hash.clone()) {
            continue;
        }
        match here.get(hash.as_str()) {
            Some(&at) => reached.push(at),
            None => walk.extend(beyond.get(&hash).into_iter().flatten().cloned()),
        }
    }
    reached.sort_unstable();
    reached.dedup();
    // Only a merge brings in more than one; each is kept unless another
    // reaches it by its parents.
    if reached.len() > 1 {
        let below = |from: usize| -> std::collections::HashSet<usize> {
            let mut out = std::collections::HashSet::new();
            let mut walk: Vec<usize> = commits[from]
                .parents
                .iter()
                .filter_map(|p| here.get(p.as_str()).copied())
                .collect();
            while let Some(at) = walk.pop() {
                if out.insert(at) {
                    walk.extend(
                        commits[at]
                            .parents
                            .iter()
                            .filter_map(|p| here.get(p.as_str()).copied()),
                    );
                }
            }
            out
        };
        let under: std::collections::HashSet<usize> =
            reached.iter().flat_map(|&at| below(at)).collect();
        reached.retain(|at| !under.contains(at));
    }
    reached.first().map(|&at| commits[at].hash.clone())
}

/// Why a commit gave no text of a file ([`Changes::text_of`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoText {
    /// The commit does not hold the file.
    Missing,
    /// What it holds cannot be read as text in the buffer's encoding.
    Unreadable,
    /// Git's own words: no repository, no such commit, no git.
    Git(String),
}

/// What a commit holds at a path ([`blob_at`]).
enum Held {
    /// A file's bytes, as git stored them.
    Bytes(Vec<u8>),
    /// Something that is no file: a folder, or a submodule's commit.
    NoBlob,
    /// Git's own words for why it gave nothing.
    Refused(String),
}

/// **The bytes `commit` stores at `path`** (from `dir`, where git runs: a
/// path written `./name` is that folder's, a bare one the repository's
/// top's).
///
/// Warning: **Only ever a blob, and only as stored.** `git cat-file blob`
/// prints the object's bytes and nothing else: no text conversion, no
/// filter, no pretty format. `git show` would print whatever the path
/// names, and a submodule's entry names a commit, which it prints with its
/// patch through the repository's text conversion, and with a format of the
/// settings' that may check a signature. Asked for an entry that is no
/// blob, `cat-file` refuses; the entry's kind is then read off the tree.
fn blob_at(dir: &Path, commit: &str, path: &std::ffi::OsStr) -> Held {
    let mut spec = std::ffi::OsString::from(commit);
    spec.push(":");
    spec.push(path);
    let out = match git(dir)
        .args(["cat-file", "blob", "--end-of-options"])
        .arg(&spec)
        .current_dir(dir)
        .output()
    {
        Ok(out) => out,
        Err(e) => return Held::Refused(e.to_string()),
    };
    if out.status.success() {
        return Held::Bytes(out.stdout);
    }
    let listed = git(dir)
        .args(["ls-tree", "-z", "--end-of-options", commit, "--"])
        .arg(path)
        .current_dir(dir)
        .output()
        .ok()
        .filter(|listed| listed.status.success())
        .map(|listed| listed.stdout)
        .unwrap_or_default();
    // `<mode> <kind> <object>\t<path>\0`, one entry for one path.
    let kind = listed.split(|&b| b == b' ').nth(1);
    match kind {
        Some(kind) if kind != b"blob" => Held::NoBlob,
        _ => Held::Refused(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

/// **git, asked for what a version of a file was** in the repository
/// holding `dir`: reading only, and a name taken to the letter and not as a
/// pattern.
fn git(dir: &Path) -> std::process::Command {
    let mut git = reading_git(dir);
    git.arg("--literal-pathspecs");
    git
}

/// **git as the editor runs it to read the repository holding `dir`**: no
/// lock taken beside another git, no question put to the terminal, nothing
/// fetched, and no program run that the repository names.
///
/// Warning: **A repository's own settings name programs git would run**,
/// and the editor reads a repository when a file in it is merely opened,
/// before anybody has said anything about the folder. So every call is made
/// with each of them off ([`settled_git`]), with every hook the
/// configuration names off by its name, and with the repository's own
/// filters held back until the folder answering for them is trusted
/// ([`filters`]).
///
/// `dir` is only what the settings are asked about: where git runs is still
/// the caller's to say.
pub fn reading_git(dir: &Path) -> std::process::Command {
    let mut git = settled_git();
    filters::hold_back(&mut git, dir);
    git
}

/// **git with every program a repository's settings could name turned
/// off**, but for its filters, which are held back by name
/// ([`reading_git`]):
///
/// - no pager (`core.pager`, `pager.<command>`);
/// - no file-system monitor (`core.fsmonitor`), which git would start for
///   every look at the work tree. A repository whose monitor is git's own
///   daemon is read a little slower for it;
/// - no transport, so no remote's `uploadpack`, no `core.sshCommand` and
///   no credential helper for a blob that is not there. Nothing a reading
///   call does needs one. The list of protocols git may use is given
///   empty in its environment (`GIT_ALLOW_PROTOCOL`), which no setting
///   overrides: `protocol.allow` alone gives way to a repository that
///   allows one protocol by name, and a git too old to know
///   `GIT_NO_LAZY_FETCH` would then fetch through it;
/// - no signature checked (`log.showSignature`), which would start
///   `gpg.program` for every signed commit listed. No format the editor
///   asks for holds one of the `G` placeholders, which check a signature
///   whatever is set;
/// - no hook: a comparison that finds a file only touched writes the
///   index back, which would run `post-index-change`. A hook kept as a
///   file is off by its folder (`core.hooksPath`); one the configuration
///   names (`hook.<name>.command`) is off for each event a reading call
///   could reach (`hook.<event>.enabled`), and each hook by its own name
///   besides ([`reading_git`]), which a git that reads the first kind but
///   not the second switch still obeys. A git older than either reads
///   neither and runs no hook of that kind. The write itself is not
///   avoided: git's comparisons that leave the index alone (`diff-index`)
///   report a file only touched as changed until the index is written;
///   so it is kept, and nothing is let run after it;
///
/// What is said per command stands beside it: a diff's external program
/// and text conversion ([`PLAIN_DIFF`]), blame's text conversion.
fn settled_git() -> std::process::Command {
    let mut git = std::process::Command::new("git");
    git.args(["--no-pager", "--no-optional-locks"])
        .args(["-c", "core.fsmonitor=false", "-c", "protocol.allow=never"])
        .args(["-c", "log.showSignature=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(
            filters::HOOK_EVENTS
                .iter()
                .flat_map(|event| ["-c".to_string(), format!("hook.{event}.enabled=false")]),
        )
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "");
    git
}

/// **Git as the tests set a repository up**, at time `at` (seconds since
/// the epoch): with nobody's configuration but what is written here, so what
/// is committed is the same on every machine. Fails the test when git does;
/// gives what git printed, trimmed.
#[cfg(test)]
pub(crate) fn git_at(dir: &Path, at: i64, args: &[&str]) -> String {
    let date = format!("@{at} +0000");
    let nobodys = std::env::temp_dir().join("yumete-git-no-config");
    if !nobodys.exists() {
        std::fs::write(&nobodys, "").unwrap();
    }
    let out = std::process::Command::new("git")
        .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", &nobodys)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Ann Writer")
        .env("GIT_AUTHOR_EMAIL", "ann@example.org")
        .env("GIT_COMMITTER_NAME", "Ann Writer")
        .env("GIT_COMMITTER_EMAIL", "ann@example.org")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// **One commit that changed a file**, as `:history` lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    /// The hash as git abbreviates it.
    pub short: String,
    /// **The commits this one is compared with**, the first being the
    /// version before it. They are the parents as git rewrites them for one
    /// path: each is the nearest ancestor that changed the file too, so each
    /// is in the same list. Empty for the commit that first added the file.
    pub parents: Vec<String>,
    /// When it was written, in seconds: git's author date, which a rebase
    /// keeps.
    pub time: i64,
    pub author: String,
    /// The first line of the message.
    pub subject: String,
    /// The whole message.
    pub message: String,
}

/// **[`log_of`]'s and [`branch_log`]'s format**, each commit a record that
/// `-z` ends with a NUL: the hash, the short hash, the parents, the time,
/// the writer's name and the subject, a line each, and after them the
/// message whole, or nothing.
///
/// Warning: **No field a commit's writer fills in can stand for another.**
/// Every field before the message is one line long (git keeps a name and a
/// subject on one line), so the message, free text, comes last
/// and is all the rest; git refuses a NUL in a message, so none ends a
/// record early. A commit made to hold one anyway gives a record whose
/// hashes are no hashes, which is left out ([`is_hash`]): what the list
/// keeps is handed back to git as revisions.
const LOG_FORMAT: &str = "%H%n%h%n%P%n%at%n%an%n%s%n";

/// **Whether `word` is a whole object name**: SHA-1's 40 hexadecimal digits
/// or SHA-256's 64.
fn is_hash(word: &str) -> bool {
    matches!(word.len(), 40 | 64) && word.bytes().all(|b| b.is_ascii_hexdigit())
}

/// **Every commit that changed `path`**, newest first as git lists them, or
/// git's own words for why it has none to give (no repository, no git).
///
/// **The same list on every machine**: the reader's own configuration
/// could follow the file through renames, print a signature before each
/// commit, or write messages in another encoding, and each would be a
/// different list read by the same parser. The name is taken to the letter
/// (`git`), so `a[1].md` is that file and no pattern.
///
/// One `git log` for the one path, asked when `:history` opens. `--parents`
/// with a path makes git name, for each commit, the earlier commits of this
/// same list it descends from; a history with branches is then walked by
/// descent, where the row below in the list may be a commit of another
/// branch. The whole list, since a list cut short cannot be searched. A file
/// git does not track has an empty list.
pub fn log_of(path: &Path) -> Result<Vec<Commit>, String> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Some(name) = path.file_name() else {
        return Err(path.display().to_string());
    };
    let out = git(dir)
        .args(["-c", "log.follow=false"])
        .args(["log", "-z", "--parents", "--encoding=UTF-8"])
        .arg(format!("--format={LOG_FORMAT}%B"))
        .arg("--")
        .arg(name)
        .current_dir(dir)
        .output()
        .map_err(|e| e.to_string())?;
    match out.status.success() {
        true => Ok(parse_log(&out.stdout)),
        false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
    }
}

/// [`log_of`]'s output, read ([`LOG_FORMAT`]): seven fields a commit, a NUL
/// after each. A record with too few fields, or whose hashes are not
/// hashes, is left out.
pub fn parse_log(raw: &[u8]) -> Vec<Commit> {
    raw.split(|&b| b == 0)
        .filter_map(|record| {
            let record = String::from_utf8_lossy(record);
            let mut fields = record.splitn(7, '\n');
            let hash = fields.next().filter(|h| is_hash(h))?.to_string();
            let short = fields
                .next()
                .filter(|h| h.len() >= 4 && hash.starts_with(*h))?
                .to_string();
            let parents: Vec<String> = fields
                .next()?
                .split_whitespace()
                .map(str::to_string)
                .collect();
            if !parents.iter().all(|p| is_hash(p)) {
                return None;
            }
            let time = fields.next()?.trim().parse().unwrap_or(0);
            let author = fields.next()?.to_string();
            let subject = fields.next()?.to_string();
            let message = fields.next()?.trim_end().to_string();
            Some(Commit {
                hash,
                short,
                parents,
                time,
                author,
                subject,
                message,
            })
        })
        .collect()
}

/// `git diff --name-status -z`, read: `X\0path\0`, or `R100\0old\0new\0`
/// after a rename or copy. One column, so every change is drawn as one still
/// to be dealt with, and an unmerged file as in conflict.
pub fn parse_name_status(raw: &[u8]) -> Vec<FileStatus> {
    let mut out = Vec::new();
    let mut fields = raw.split(|&b| b == 0).filter(|f| !f.is_empty());
    let text = |f: &[u8]| String::from_utf8_lossy(f).into_owned();
    while let Some(field) = fields.next() {
        let kind = field[0] as char;
        let Some(first) = fields.next().map(text) else {
            break;
        };
        let (path, was) = match kind {
            'R' | 'C' => match fields.next() {
                Some(new) => (text(new), Some(first)),
                None => break,
            },
            _ => (first, None),
        };
        let (letter, staging) = match kind {
            'A' => ('A', Staging::Unstaged),
            'D' => ('D', Staging::Unstaged),
            'R' | 'C' => ('R', Staging::Unstaged),
            'U' => ('C', Staging::Conflict),
            _ => ('M', Staging::Unstaged),
        };
        out.push(FileStatus {
            path,
            letter,
            staging,
            was,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// helix's `[G` and `]G`: the first change and the last, by where each
    /// run starts.
    #[test]
    fn the_first_and_the_last_change() {
        let diff = "@@ -2,0 +3,2 @@\n+a\n+b\n@@ -9 +11 @@\n-c\n+d\n";
        let changes = Changes::from_diff(diff, 20);
        assert_eq!(changes.hunk_at_the_end(false), Some(2));
        assert_eq!(changes.hunk_at_the_end(true), Some(10));
        assert_eq!(Changes::default().hunk_at_the_end(true), None);
    }

    /// **A `HEAD` naming what is no small file of the repository's is no
    /// mark**, and nothing it names keeps the reader waiting: a path outside
    /// `refs/`, one that climbs out, a pipe, a device or a file too long to
    /// be a ref. Each look is timed, so a regression fails rather than
    /// hangs.
    #[cfg(unix)]
    #[test]
    fn a_head_naming_what_is_no_small_file_is_no_mark() {
        let dir = std::env::temp_dir().join(format!("yumete-head-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let git = dir.join("repo/.git");
        std::fs::create_dir_all(git.join("refs/heads")).unwrap();
        let file = dir.join("repo/a.md");
        std::fs::write(&file, "a line\n").unwrap();
        let pipe = |at: &Path| {
            let made = std::process::Command::new("mkfifo").arg(at).status();
            assert!(made.is_ok_and(|s| s.success()), "mkfifo {}", at.display());
        };
        let fifo = dir.join("fifo");
        pipe(&fifo);
        let look = |file: &Path| {
            let (tx, rx) = std::sync::mpsc::channel();
            let file = file.to_path_buf();
            std::thread::spawn(move || {
                let _ = tx.send(Changes::head_mark(&file));
            });
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .expect("head_mark answers without waiting")
        };
        let head = |text: &str| std::fs::write(git.join("HEAD"), text).unwrap();
        let hash = "e".repeat(40);
        std::fs::write(git.join("refs/heads/main"), format!("{hash}\n")).unwrap();
        head("ref: refs/heads/main\n");
        assert!(look(&file).is_some_and(|mark| mark.contains(&hash)));

        for named in [
            format!("ref: {}\n", fifo.display()),
            "ref: refs/../../../fifo\n".to_string(),
            "ref: refs/heads/../../HEAD\n".to_string(),
            "ref: /dev/zero\n".to_string(),
            "ref: heads/main\n".to_string(),
        ] {
            head(&named);
            assert_eq!(look(&file), None, "{named:?}");
        }
        // A ref that is a pipe or a device is not read: the branch's name
        // stands alone.
        pipe(&git.join("refs/heads/piped"));
        head("ref: refs/heads/piped\n");
        assert!(look(&file).is_some_and(|mark| mark.contains("piped")));
        std::os::unix::fs::symlink("/dev/zero", git.join("refs/heads/zero")).unwrap();
        head("ref: refs/heads/zero\n");
        assert!(look(&file).is_some_and(|mark| mark.contains("zero")));
        // `HEAD` itself a pipe, or longer than a ref can be.
        std::fs::remove_file(git.join("HEAD")).unwrap();
        pipe(&git.join("HEAD"));
        assert_eq!(look(&file), None, "HEAD a pipe");
        std::fs::remove_file(git.join("HEAD")).unwrap();
        let big = std::fs::File::create(git.join("HEAD")).unwrap();
        big.set_len(1 << 30).unwrap();
        assert_eq!(look(&file), None, "HEAD a gigabyte");

        // A `.git` file points from the folder holding it, and a second
        // work tree finds its branch in the repository it shares.
        let tree = dir.join("tree");
        let private = git.join("worktrees/tree");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::write(tree.join(".git"), "gitdir: ../repo/.git/worktrees/tree\n").unwrap();
        std::fs::write(private.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(private.join("commondir"), "../..\n").unwrap();
        let other = tree.join("b.md");
        assert!(look(&other).is_some_and(|mark| mark.contains(&hash)));
        std::fs::remove_file(tree.join(".git")).unwrap();
        pipe(&tree.join(".git"));
        assert_eq!(look(&other), None, "a .git that is a pipe");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A log of two commits: the fields, a message of several lines, the
    /// parents as a list, and the commit that added the file with none.
    #[test]
    fn a_log_is_read_into_commits() {
        let (a, b, c) = ("a".repeat(40), "b".repeat(40), "c".repeat(64));
        let raw = format!(
            "{a}\naaaa\n{b} {c}\n1700000100\nAnn Lee\n[core] second\n[core] second\n\nwith a body\n\0{b}\nbbbb\n\n1700000000\nAnn Lee\nfirst\nfirst\n\0"
        );
        let got = parse_log(raw.as_bytes());
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].hash, a);
        assert_eq!(got[0].short, "aaaa");
        assert_eq!(got[0].parents, vec![b.clone(), c]);
        assert_eq!(got[0].time, 1_700_000_100);
        assert_eq!(got[0].author, "Ann Lee");
        assert_eq!(got[0].subject, "[core] second");
        assert_eq!(got[0].message, "[core] second\n\nwith a body");
        assert!(got[1].parents.is_empty(), "the commit that added the file");
        assert_eq!(got[1].message, "first");
    }

    /// Nothing printed is no commits, and half a record is left out.
    #[test]
    fn an_empty_or_cut_log_is_no_commits() {
        assert!(parse_log(b"").is_empty());
        assert!(parse_log(format!("{}\naaaa\n", "a".repeat(40)).as_bytes()).is_empty());
    }

    /// **A record whose hashes are not hashes is no commit**: what the
    /// list keeps goes back to git as a revision, and a word made to look
    /// like an option must never be one.
    #[test]
    fn a_record_with_no_hash_is_no_commit() {
        let b = "b".repeat(40);
        for bad in [
            "--output=x\nabcd\n\n1\nAnn\ns\nm\0".to_string(),
            "abc1234\nabc1\n\n1\nAnn\ns\nm\0".to_string(),
            format!("{b}\nxyz\n\n1\nAnn\ns\nm\0"),
            format!("{b}\nbbbb\n--all\n1\nAnn\ns\nm\0"),
        ] {
            assert!(parse_log(bad.as_bytes()).is_empty(), "{bad:?}");
        }
    }

    /// `git status -z` read into VS Code's letters, coloured by the index:
    /// what is all staged is green, what still has working-tree
    /// changes is gold, a conflict red.
    #[test]
    fn status_is_read_into_letters_and_staging() {
        let raw = b" M edited.md\0M  staged.md\0MM half.md\0?? new.md\0A  added.md\0AM added-then-edited.md\0 D gone.md\0R  to.md\0from.md\0UU fight.md\0!! ignored.md\0";
        let got: Vec<(String, char, Staging)> = parse_status(raw)
            .into_iter()
            .map(|f| (f.path, f.letter, f.staging))
            .collect();
        let want = [
            ("edited.md", 'M', Staging::Unstaged),
            ("staged.md", 'M', Staging::Staged),
            ("half.md", 'M', Staging::Unstaged),
            ("new.md", 'U', Staging::Unstaged),
            ("added.md", 'A', Staging::Staged),
            ("added-then-edited.md", 'A', Staging::Unstaged),
            ("gone.md", 'D', Staging::Unstaged),
            ("to.md", 'R', Staging::Staged),
            ("fight.md", 'C', Staging::Conflict),
        ];
        let want: Vec<(String, char, Staging)> = want
            .iter()
            .map(|(p, l, s)| (p.to_string(), *l, *s))
            .collect();
        assert_eq!(got, want);
    }

    /// `git diff --name-status -z <commit>` read into the same letters: a
    /// rename keeps the name it had, for asking git what it held then.
    #[test]
    fn name_status_is_read_into_letters_and_the_old_name() {
        let raw = b"M\0edited.md\0A\0new.md\0D\0gone/old.md\0R087\0from.md\0to.md\0C100\0src.md\0copy.md\0T\0link\0U\0fight.md\0";
        let got: Vec<(String, char, Option<String>)> = parse_name_status(raw)
            .into_iter()
            .map(|f| (f.path, f.letter, f.was))
            .collect();
        let want = [
            ("edited.md", 'M', None),
            ("new.md", 'A', None),
            ("gone/old.md", 'D', None),
            ("to.md", 'R', Some("from.md")),
            ("copy.md", 'R', Some("src.md")),
            ("link", 'M', None),
            ("fight.md", 'C', None),
        ];
        let want: Vec<(String, char, Option<String>)> = want
            .iter()
            .map(|(p, l, w)| (p.to_string(), *l, w.map(str::to_string)))
            .collect();
        assert_eq!(got, want);
        let staging: Vec<Staging> = parse_name_status(raw)
            .into_iter()
            .map(|f| f.staging)
            .collect();
        assert_eq!(
            staging.last(),
            Some(&Staging::Conflict),
            "unmerged is a conflict"
        );
        assert!(staging[..6].iter().all(|s| *s == Staging::Unstaged));
    }

    /// **改之前寫的是什麼，也要留着**。
    ///
    /// `-U0` 的 `-` 那幾行不扔：「看這一塊改前長什麼樣」要的正是它們。
    #[test]
    fn a_change_remembers_what_the_line_used_to_say() {
        let c = parse(
            "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-老的那一行\n+新的那一行\n@@ -5,2 +6,0 @@\n-甲\n-乙\n",
            9,
        );
        let changed = c.run_at(0).expect("第一行改過");
        assert_eq!(changed.how, Change::Changed);
        assert_eq!(changed.was, ["老的那一行"], "改之前那一行");
        // 剪掉的那兩行記在剪口上。
        let cut = c.run_at(5).or_else(|| c.run_at(6)).expect("剪口在");
        assert!(cut.how.is_cut());
        assert_eq!(cut.was, ["甲", "乙"], "剪掉的是這兩行");
        // **舊行號**：`@@ -1 +1 @@` 的第一段、`@@ -5,2 +6,0 @@` 的第五行。
        assert_eq!(changed.was_at, 1, "改過的那一段在 HEAD 裏從第 1 行起");
        assert_eq!(cut.was_at, 5, "剪掉的那兩行在 HEAD 裏從第 5 行起");
        // Warning: `--- a/x` 是檔頭，不是刪掉的行。
        assert!(
            c.runs
                .iter()
                .all(|run| !run.was.iter().any(|line| line.starts_with("-- a/"))),
            "檔頭混進原文了"
        );
    }

    /// **A removed `---` is a removed line**: a Markdown rule or
    /// a front-matter fence shows as `----` inside a hunk, and was skipped as
    /// a file header, so restoring the change lost it.
    #[test]
    fn a_removed_rule_is_kept_for_restoring() {
        let c = parse(
            "--- a/doc.md\n+++ b/doc.md\n@@ -2,2 +2 @@\n----\n----\n+NEW\n",
            3,
        );
        let run = c.run_at(1).expect("line 2 changed");
        assert_eq!(run.was, ["---", "---"]);
    }

    #[test]
    fn a_pure_insertion_is_added() {
        // 第 3 行（1 起算）起新添兩行。
        let c = parse("@@ -2,0 +3,2 @@\n+甲\n+乙\n", 10);
        assert_eq!(c.at(1), None);
        assert_eq!(c.at(2), Some(Change::Added));
        assert_eq!(c.at(3), Some(Change::Added));
        assert_eq!(c.at(4), None);
    }

    #[test]
    fn a_hunk_with_no_comma_counts_one_line() {
        let c = parse("@@ -5 +5 @@\n-舊\n+新\n", 10);
        assert_eq!(c.at(3), None);
        assert_eq!(c.at(4), Some(Change::Changed));
        assert_eq!(c.at(5), None);
    }

    #[test]
    fn a_pure_deletion_marks_the_line_below_the_gap() {
        // 舊檔的第 5 行沒了；`+4,0` 的 4 是缺口**上面**那一行。
        let c = parse("@@ -5,1 +4,0 @@\n-沒了\n", 10);
        assert_eq!(c.at(3), None, "缺口上面那一行自己沒動過");
        assert_eq!(c.at(4), Some(Change::CutAbove));
        assert_eq!(c.at(5), None);
    }

    #[test]
    fn a_deletion_at_the_top_marks_the_first_line() {
        let c = parse("@@ -1,2 +0,0 @@\n-甲\n-乙\n", 10);
        assert_eq!(c.at(0), Some(Change::CutAbove));
        assert_eq!(c.at(1), None);
    }

    #[test]
    fn a_deletion_at_the_foot_marks_under_the_last_line() {
        // 十行的檔，尾巴上剪掉三行：缺口下面沒有行了。
        let c = parse("@@ -11,3 +10,0 @@\n-甲\n-乙\n-丙\n", 10);
        assert_eq!(c.at(9), Some(Change::CutBelow));
        assert_eq!(c.at(8), None);
    }

    #[test]
    fn several_hunks_keep_their_own_lines() {
        let diff = "diff --git a/x b/x\n--- a/x\n+++ b/x\n\
                    @@ -1,0 +1,1 @@\n+新\n\
                    @@ -8,2 +9,2 @@\n-舊\n-舊\n+改\n+改\n";
        let c = parse(diff, 20);
        assert_eq!(c.at(0), Some(Change::Added));
        assert_eq!(c.at(1), None);
        assert_eq!(c.at(8), Some(Change::Changed));
        assert_eq!(c.at(9), Some(Change::Changed));
        assert_eq!(c.at(10), None);
    }

    #[test]
    fn a_whole_new_file_is_one_run_not_twenty_thousand() {
        let c = parse("@@ -0,0 +1,20000 @@\n", 20000);
        assert_eq!(c.runs.len(), 1);
        assert_eq!(c.at(19_999), Some(Change::Added));
    }

    #[test]
    fn rubbish_is_not_a_hunk() {
        assert!(parse("@@ 亂寫 @@\n@@\nhello\n", 10).is_empty());
    }
}
