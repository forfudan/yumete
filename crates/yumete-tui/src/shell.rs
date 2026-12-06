use super::*;

/// Run a command line through the shell and bring back what it said.
///
/// Through the shell, not split by hand: a writer typing `:sh wc -w *.md | sort`
/// means the pipe and the glob, and a command line that quietly did not is
/// worse than one that says it cannot.
pub(crate) fn run_capturing(
    line: &str,
    input: Option<&str>,
    in_dir: &std::path::Path,
) -> io::Result<Ran> {
    let mut child = shell_command(line, in_dir)
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Warning: **The manuscript goes down the pipe on its own thread.** Writing it
    // here and only then reading the answer deadlocks on anything longer than
    // a pipe buffer: a filter that reads and writes as it goes (`sed`, `cat`,
    // `opencc` — nearly all of them) fills its stdout, blocks on the write,
    // and stops draining its stdin, while this side is still blocked filling
    // it. Both wait forever, **on the main thread** — the screen freezes, no
    // key answers, `:w` cannot be typed, and only `kill -9` ends it, which
    // skips the panic handler and so writes no recovery copy. Measured before
    // the fix: `:!cat` hung at ~150 KB, `:!sed` at ~200,000 characters,
    // `:convert` with real opencc at 3.1 MB. `sort` never hung, which is why
    // the manual's own example was safe and this stayed hidden.
    //
    // Writing on a thread while the parent drains stdout means neither side
    // can be the one that stops reading.
    let feeder = match (input, child.stdin.take()) {
        (Some(text), Some(mut pipe)) => {
            let text = text.to_string();
            Some(std::thread::spawn(move || {
                // Written and *closed* — a filter still waiting for more input
                // never gets round to answering. `pipe` is dropped at the end
                // of the closure, which is the close.
                io::Write::write_all(&mut pipe, text.as_bytes())
            }))
        }
        // Nothing to feed, or the child took no stdin: nothing to close either.
        _ => None,
    };
    let out = child.wait_with_output()?;
    if let Some(feeder) = feeder {
        // A filter is allowed to stop reading early (`head -1` does), and the
        // broken pipe that follows is not the writer's failure — the exit
        // status is what says whether the run worked. A panic in the thread is
        // not reachable from `write_all`, and treating it as a failed run is
        // the safe reading if it ever were.
        match feeder.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) if err.kind() == io::ErrorKind::BrokenPipe => {}
            Ok(Err(err)) => return Err(err),
            Err(_) => return Err(io::Error::other("could not feed the command")),
        }
    }
    Ok(Ran {
        ok: out.status.success(),
        said: String::from_utf8_lossy(&out.stdout).into_owned(),
        complained: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

/// What a command said, and whether it thinks it worked.
///
/// The two streams are kept apart because the two callers want different
/// things: `:sh` is *showing* you the run and wants the complaints in with the
/// answer, while `!` is *editing your text* and must never put either a
/// complaint or a half-answer into it.
pub(crate) struct Ran {
    pub(crate) ok: bool,
    pub(crate) said: String,
    pub(crate) complained: String,
}

impl Ran {
    /// The one line worth putting on the status bar.
    ///
    /// The first line of what the command complained of, without the
    /// terminal colours many commands write even into a pipe: the status
    /// line would show their escapes as text.
    pub(crate) fn why(&self) -> String {
        let plain = without_escapes(&self.complained);
        plain
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| say!("shell.failed"))
    }
}

/// `text` without its terminal escape sequences (`ESC [ … m` and the other
/// CSI ones, and a lone `ESC` with the character after it).
pub(crate) fn without_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        // CSI: parameters and intermediates, then one final byte.
        if let Some('[') = chars.next() {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    out
}

/// **跑一條命令，`C-c` 只打中它，不打中編輯器。**
///
/// Warning: **`:!` 是把終端整個還回去的**（見 [`hand_over`]），於是命令和 yumete 在同一
/// 個前台進程組裏——`C-c` 發給整個組，兩個一起死，而死的那一個手上還握着沒存的稿子。
///
/// 標準的兩手：**父進程在子進程跑的時候忽略 `SIGINT`，子進程在 `exec` 之前恢復成默認**。
/// ⚠ **第二手少不了**：忽略會**跨 `exec` 繼承**，只做第一手的話連命令自己也不理 `C-c`，
/// 那就更糟——人按了半天停不下來。
///
/// `SIGQUIT`（`C-\`）同理一起管。沒動 `SIGTSTP`（`C-z`）：那要整套作業控制
/// （`setpgid` ＋ `tcsetpgrp` ＋ 躲 `SIGTTOU`），而這一支只是為了讓 `C-c` 停對人。
#[cfg(not(windows))]
fn run_in_the_terminal(
    line: &str,
    in_dir: &std::path::Path,
) -> io::Result<std::process::ExitStatus> {
    use std::os::unix::process::CommandExt;
    let mut cmd = shell_command(line, in_dir);
    // Safety: `pre_exec` 跑在 fork 之後、exec 之前，那一刻只有一條執行緒，
    // 而 `signal` 是 async-signal-safe 的。
    unsafe {
        cmd.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGQUIT, libc::SIG_DFL);
            Ok(())
        });
    }
    let (was_int, was_quit) = unsafe {
        (
            libc::signal(libc::SIGINT, libc::SIG_IGN),
            libc::signal(libc::SIGQUIT, libc::SIG_IGN),
        )
    };
    // Started with standard error the process's own: a formula being drawn
    // may point it away for a moment (`tex.rs`).
    let status = {
        let steady = crate::tex::stderr_steady();
        let child = cmd.spawn();
        drop(steady);
        child.and_then(|mut child| child.wait())
    };
    unsafe {
        libc::signal(libc::SIGINT, was_int);
        libc::signal(libc::SIGQUIT, was_quit);
    }
    status
}

/// 同一件事在 Windows 上的形狀：沒有 POSIX 信號，兩手併成一手。
///
/// 控制臺上按 `C-c`，Windows 在**掛在那個控制臺上的每一個進程**裏起一條執行緒去跑
/// 它自己那串處理函數；誰都沒裝，默認就是死。所以這一端只要**編輯器自己裝一個什麽
/// 都不做、回 `TRUE` 的處理函數**，跑完撤掉。
///
/// Warning: **裝的得是一個真的處理函數，不能是 `SetConsoleCtrlHandler(None, TRUE)`。**
/// 後者是「本進程忽略 `C-c`」那一格旗標，而那一格**跨 `CreateProcess` 繼承**——於是
/// 命令自己也不理 `C-c` 了，正是 unix 那一端 `pre_exec` 要撤掉的同一個坑。處理函數
/// 是每個進程自己的、不繼承，所以子進程照樣收得到、照樣自己死。
///
/// 只接 `C-c` 與 `C-Break`，別的（關窗口、註銷、關機）回 `FALSE` 讓默認那串接着
/// 走——那幾則說的不是「停下手上這條命令」。
#[cfg(windows)]
fn run_in_the_terminal(
    line: &str,
    in_dir: &std::path::Path,
) -> io::Result<std::process::ExitStatus> {
    use windows_sys::Win32::System::Console::{
        SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT,
    };
    unsafe extern "system" fn swallow(kind: u32) -> i32 {
        match kind {
            CTRL_C_EVENT | CTRL_BREAK_EVENT => 1,
            _ => 0,
        }
    }
    // Safety: 往本進程那串處理函數上掛一個，再摘掉同一個。
    unsafe { SetConsoleCtrlHandler(Some(swallow), 1) };
    // Started with standard error the process's own (`tex.rs`).
    let status = {
        let steady = crate::tex::stderr_steady();
        let child = shell_command(line, in_dir).spawn();
        drop(steady);
        child.and_then(|mut child| child.wait())
    };
    unsafe { SetConsoleCtrlHandler(Some(swallow), 0) };
    status
}

/// **`C-z`: stop until `fg`** (helix's `suspend`). Everything
/// the terminal was asked for is put back first, as on the way out (the
/// keyboard's flags, the mouse, the three colours), and asked for again
/// after. `false` where there is no job control to stop for.
pub(crate) fn suspend_to_the_shell<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<bool> {
    if !cfg!(unix) {
        return Ok(false);
    }
    step_aside(terminal, enhanced, all_keys)?;
    #[cfg(unix)]
    // Safety: raising a signal at this process; the shell's `fg` sends the
    // `SIGCONT` that lets `raise` return.
    unsafe {
        libc::raise(libc::SIGTSTP);
    }
    step_back(terminal, enhanced, all_keys)?;
    Ok(true)
}

/// **Give the terminal back as it was found**, for the shell (`C-z`) or a
/// program (`:!`, `:run-in-terminal`): the keyboard protocol, mouse,
/// pastes, cursor shape and colours as the terminal had them, the
/// pictures freed, the main screen showing.
fn step_aside<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<()> {
    if enhanced {
        if all_keys {
            let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
        }
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        DisableFocusChange,
        SetCursorStyle::DefaultUserShape
    );
    let _ = write!(stdout(), "\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    // The pictures are freed as on the way out, or a formula or a page can
    // stay on the shell's screen; the next frame uploads them again.
    let _ = stdout().write_all(&crate::graphics::release_all());
    execute!(
        terminal.backend_mut(),
        ratatui::crossterm::terminal::LeaveAlternateScreen
    )?;
    let _ = terminal.show_cursor();
    ratatui::crossterm::terminal::disable_raw_mode()?;
    let _ = io::Write::flush(&mut stdout());
    Ok(())
}

/// **Take the terminal again** after [`step_aside`], everything the editor
/// asked of it asked again and the screen drawn afresh.
fn step_back<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<()> {
    ratatui::crossterm::terminal::enable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        ratatui::crossterm::terminal::EnterAlternateScreen
    )?;
    // The pictures may have gone with the screen; upload again.
    crate::graphics::forget();
    if MOUSE_HELD.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = execute!(stdout(), EnableMouseCapture);
    }
    let _ = execute!(
        stdout(),
        EnableBracketedPaste,
        // Asked for so a lost Shift release can be noticed: ⌘-Tab away with a
        // modifier down and the release never arrives (see `ShiftTap`).
        EnableFocusChange
    );
    if enhanced {
        let base = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
            | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
            | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS;
        let _ = execute!(stdout(), PushKeyboardEnhancementFlags(base));
        if all_keys {
            let _ = execute!(
                stdout(),
                PushKeyboardEnhancementFlags(
                    base | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
                )
            );
        }
    }
    terminal.clear()?;
    Ok(())
}

/// **Give a program the terminal until it ends** (`:run-in-terminal`,
/// lazygit, yazi), with no key asked for afterwards: a program that draws
/// the whole screen has nothing left on it to read.
pub(crate) fn hand_over_program<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    line: &str,
    in_dir: &std::path::Path,
    enhanced: bool,
    all_keys: bool,
) -> io::Result<std::process::ExitStatus> {
    step_aside(terminal, enhanced, all_keys)?;
    pause_the_reader();
    let status = run_in_the_terminal(line, in_dir);
    resume_the_reader();
    step_back(terminal, enhanced, all_keys)?;
    status
}

/// **What the status line says of a run in the terminal that failed**, or
/// `None` when it succeeded. One rule for every route that hands a program
/// the terminal (`:!`, `:run-in-terminal`, lazygit, yazi): the shell's own
/// complaint went to a screen the editor has since taken back, so a program
/// that is not there is named here rather than called finished.
pub(crate) fn failed_run(line: &str, status: &std::process::ExitStatus) -> Option<String> {
    if status.success() {
        return None;
    }
    let program = line.split_whitespace().next().unwrap_or("").to_string();
    Some(match status.code() {
        // A POSIX shell's 127, and cmd.exe's 9009.
        Some(127 | 9009) => say!("shell.program-not-found", program),
        Some(126) => say!("shell.program-not-runnable", program),
        _ => say!("shell.finished", format!("{line} — {status}")),
    })
}

/// Give the terminal back, run the command in it, and take it again.
///
/// This is what `:!` has meant since vi, and it is the only honest answer to
/// "where do I see it run": **in the terminal you started the editor in**. A
/// captured pipe cannot show a progress bar, cannot colour anything, and cannot
/// ask you a question. So the editor gets off the screen for the duration and
/// waits for a key before taking it back, so what was printed can be read.
pub(crate) fn hand_over<B: ratatui::backend::Backend + io::Write>(
    terminal: &mut ratatui::Terminal<B>,
    line: &str,
    events: &std::sync::mpsc::Receiver<Arrival>,
    in_dir: &std::path::Path,
    enhanced: bool,
    all_keys: bool,
    system_ime: &mut crate::system_ime::SystemIme,
) -> io::Result<std::process::ExitStatus> {
    step_aside(terminal, enhanced, all_keys)?;
    pause_the_reader();
    let status = run_in_the_terminal(line, in_dir);
    resume_the_reader();
    // **The key that comes back is the editor's**: the system's input
    // method, given to the program, is set aside again, or it composes the
    // key pressed to return and nothing reaches the editor.
    system_ime.want(true);
    println!();
    match &status {
        Ok(code) if code.success() => println!("[{line}]"),
        Ok(code) => println!("[{line} — {code}]"),
        Err(err) => println!("[{line} — {err}]"),
    }
    println!("{}", say!("shell.press-any-key"));
    let _ = io::Write::flush(&mut stdout());
    ratatui::crossterm::terminal::enable_raw_mode()?;
    // Anything at all: this is "I have read it", not a command.
    //
    // **From the reader, not from the terminal.** Since #360 a thread of its
    // own is the only thing reading stdin, so a second reader here would race
    // it for the key — and lose, because the thread is already blocked in
    // `read`. This waited forever the first time it was tried.
    loop {
        match events.recv() {
            Ok(Arrival::Terminal(Ok(Event::Key(key)))) if is_actionable(key.kind) => break,
            Ok(Arrival::Terminal(Ok(_))) | Ok(Arrival::Answer) => {}
            // The terminal has nothing more to say; do not wait for a key that
            // is not coming.
            Ok(Arrival::HungUp) | Ok(Arrival::Terminal(Err(_))) | Err(_) => break,
        }
    }
    step_back(terminal, enhanced, all_keys)?;
    status
}

/// A command that runs `line` through the shell.
///
/// The program and the flag come from **one** place because they are one
/// decision: `cmd.exe` wants `/C` and every Unix shell wants `-c`, and a call
/// site that got the program right and the flag wrong would run a shell that
/// sits waiting for input on a terminal the editor has taken over.
///
/// `$SHELL` on Unix, `%ComSpec%` on Windows — what the machine says it uses,
/// falling back to what it is certain to have.
/// Warning: **跑在[工作路徑][`yumete_core::editor::Editor::working_dir`]上。**
/// 不設 `current_dir` 的話，外部命令繼承的是**進程的 cwd**——`:cd` 改了也沒用，
/// 而 vim 的 `:help current-directory` 明寫着那一條「It also makes a difference
/// for executing external commands, e.g. `:!ls`」。
pub(crate) fn shell_command(line: &str, in_dir: &std::path::Path) -> std::process::Command {
    #[cfg(windows)]
    {
        let shell = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".to_string());
        let mut command = std::process::Command::new(shell);
        // `/C` and not `/c`: identical to `cmd.exe`, and it reads as a flag
        // rather than as a stray letter in the line being run.
        //
        // Warning: **the line goes over as written, in one pair of quotes that
        // `/S` takes off.** `arg` would quote it again the C runtime's way,
        // each `"` as `\"`, and cmd.exe does not read `\"`: `decimo "1+1"`
        // would reach decimo with the quote marks in its argument.
        use std::os::windows::process::CommandExt;
        command.arg("/S").arg("/C").raw_arg(format!("\"{line}\""));
        command.current_dir(in_dir);
        command
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
        let mut command = std::process::Command::new(shell);
        command.arg("-c").arg(line);
        command.current_dir(in_dir);
        command
    }
}

/// `~` at the front of a path, the way a shell would read it.
///
/// The config crate's, so that a `~` in a command line and a `~` in
/// `config.toml` mean the same directory — including on Windows, where the
/// home is `%USERPROFILE%` and nobody sets `HOME`.
pub(crate) fn shellexpand(path: &str) -> String {
    yumete_config::expand_tilde(path)
}

/// Run what a language declares for this verb (Feature #197).
///
/// **No shell.** The line is split by [`yumete_config::Runner::argv`] and the
/// placeholders become whole arguments, so nothing in a file name can turn
/// into a second command — which is what makes it safe for a *project's* config
/// to declare these, and a project's config is where they belong: whether a
/// `.typ` is formatted by `typstfmt` is a fact about this book, not about the
/// editor.
///
/// Warning: **The program is looked for as a server is** ([`crate::server::Servers::program_to_run`]):
/// in the project first, a project's own copy only once its folder is trusted,
/// and a pixi one in its environment. `mojo` lives in the project far more
/// often than on `PATH`.
pub(crate) fn run_for_language(
    editor: &mut Editor,
    config: &Config,
    want: &yumete_core::editor::LanguageRun,
    servers: &crate::server::Servers,
) -> String {
    // 外部程序跑在工作路徑上，同 `!cmd`。
    let here = editor.working_dir();
    let Some(runner) = config
        .language
        .get(&want.language)
        .and_then(|verbs| verbs.get(&want.verb))
    else {
        return say!("language.no-such-action", want.language, want.verb);
    };
    // Warning: **交給程序的是絕對路徑。** 緩衝區存的路徑
    // 是**當初給的樣子**（可能是 `src/a.rs` 這種相對的），而這一支把子進程
    // 放在工作路徑上跑——給相對路徑的話 `rustfmt src/a.rs` 在 `/repo/src` 裏找
    // `/repo/src/src/a.rs`。
    let file = match want.path.is_absolute() {
        true => want.path.clone(),
        false => std::env::current_dir().unwrap_or_default().join(&want.path),
    };
    let file = file.display().to_string();
    let Some(argv) = runner.argv(&file) else {
        return say!("command.broken-line", runner.run);
    };
    let Some((program, args)) = argv.split_first() else {
        return say!("command.broken-line", runner.run);
    };
    // A server is started by `:preview`, which looks for it itself.
    let at = match runner.kind {
        yumete_config::RunKind::Server => std::path::PathBuf::from(program),
        _ => {
            use crate::server::ToRun;
            match servers.program_to_run(editor, program) {
                ToRun::At(at) => at,
                ToRun::Asked => return say!("language.waits-for-trust", want.verb, program),
                ToRun::Untrusted => return say!("language.untrusted", want.verb, program),
                // Run by its name, so the system's answer names it missing.
                ToRun::Missing => std::path::PathBuf::from(program),
            }
        }
    };
    match runner.kind {
        // The buffer goes in and comes back: the file on disk is not touched,
        // so a formatter that fails cannot destroy anything, and `u` takes the
        // formatting back like any other edit.
        yumete_config::RunKind::Filter => {
            let text = editor.current_buffer().text();
            match run_program(&at, args, Some(&text), &here) {
                Ok(ran) if ran.ok => {
                    // **整份進去，整份回來。** 不走 `provide_pipe_output`：
                    // 那一支換的是選區——Normal 模式下選區是一個字，於是整份格
                    // 式化好的稿子會貼在那一個字上，原文留在後面。
                    editor.provide_formatted_text(&ran.said);
                    say!("language.replaced", want.verb)
                }
                Ok(ran) => say!("language.text-untouched", ran.why()),
                Err(err) => cannot_run(program, &err),
            }
        }
        // It reads and rewrites the file itself, so the buffer is re-read
        // afterwards — and only when it is clean, because re-reading over
        // unsaved changes is losing them.
        yumete_config::RunKind::Once => {
            if editor.current_buffer().is_modified() {
                return say!("language.save-first");
            }
            match run_program(&at, args, None, &here) {
                Ok(ran) if ran.ok => {
                    let _ = editor.current_buffer_mut().reread();
                    say!("language.done", want.verb)
                }
                Ok(ran) => say!("find.file-and-message", want.verb, ran.why()),
                Err(err) => cannot_run(program, &err),
            }
        }
        // A server is a life of its own; `:preview` owns that path.
        yumete_config::RunKind::Server => {
            say!("language.is-a-server", want.verb)
        }
    }
}

/// Why a language's program did not run: the words `:!` uses for a missing
/// program, else the system's own.
fn cannot_run(program: &str, err: &io::Error) -> String {
    yumete_core::messages::could_not_start(program, err)
        .unwrap_or_else(|| say!("language.cannot-run", err))
}

/// Run a program **directly**, with no shell between, in its environment
/// when it lives in one ([`crate::server::command_at`]).
fn run_program(
    program: &std::path::Path,
    args: &[String],
    input: Option<&str>,
    in_dir: &std::path::Path,
) -> io::Result<Ran> {
    let mut child = crate::server::command_at(program)
        .args(args)
        .current_dir(in_dir)
        .stdin(match input.is_some() {
            true => std::process::Stdio::piped(),
            false => std::process::Stdio::null(),
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // Warning: **餵料要在另一條線程上** —— 同 [`run_capturing`]，同一個理由：直接
    // `write_all` 再 `wait_with_output` 的話，子進程的 stdout 管道一滿
    // （macOS 64 KB）它就不再讀 stdin，兩邊一起等。**屏幕凍住、`:w` 敲不進去、
    // 只能 `kill -9`，而 `kill -9` 跳過 panic 鉤子，一份搶救副本都不寫。**
    //
    // 這一支走的是 `[language.<語言>]` 的 `kind = "filter"` ＋ `:format`，和
    // `run_capturing`（`:!cat` 在 ~150 KB、`:convert` 3.1 MB 就會掛）是同一個檔裏
    // 兩支孿生函數，要一起守這一條。
    let feeder = match (input, child.stdin.take()) {
        (Some(text), Some(mut pipe)) => {
            let text = text.to_string();
            // 寫完**並且關掉**——還等着更多輸入的過濾器不會回答。`pipe` 在閉包
            // 末尾被丟掉，那一下就是關。
            Some(std::thread::spawn(move || {
                io::Write::write_all(&mut pipe, text.as_bytes())
            }))
        }
        _ => None,
    };
    let out = child.wait_with_output()?;
    if let Some(feeder) = feeder {
        // 過濾器可以提前不讀了（`head -1` 就是），隨之而來的 broken pipe 不是寫
        // 的那一頭的錯——這一趟成沒成，看退出碼。
        match feeder.join() {
            Ok(Ok(())) => {}
            Ok(Err(err)) if err.kind() == io::ErrorKind::BrokenPipe => {}
            Ok(Err(err)) => return Err(err),
            Err(_) => return Err(io::Error::other("the writer did not finish")),
        }
    }
    Ok(Ran {
        ok: out.status.success(),
        said: String::from_utf8_lossy(&out.stdout).into_owned(),
        complained: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}
