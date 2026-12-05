use super::*;

/// A typesetter running in the background, and where its output is to be seen.
///
/// **Not a terminal panel.** What a preview server has to say is one line — the
/// address — and after that it is a process that should be left alone. Giving
/// it a pane would mean watching a log scroll where the writing used to be, and
/// would cost this editor a terminal emulator it is already sitting inside one
/// of. A job is a handle, an address, and a way to stop it.
pub(crate) struct Job {
    what: &'static str,
    pub(crate) child: std::process::Child,
    /// The addresses it printed, once it has printed them.
    pub(crate) said: std::sync::mpsc::Receiver<Addresses>,
    /// **The document it is previewing**: when the preview shown in the
    /// browser moves to another document, or closes with its last buffer,
    /// this one is stopped and, for the next, another started.
    file: std::path::PathBuf,
    /// The preview it shows, by its tab's id.
    preview: u64,
    /// The address the browser already had open when this one started in
    /// place of another: the page there reconnects by itself, and is not
    /// opened a second time.
    pub(crate) shown: Option<String>,
    /// **The socket the buffer goes down** — see [`yumete_core::preview`].
    ///
    /// `None` until the server has printed its control address and the dial
    /// has succeeded, and `None` again for ever if it failed: a preview that
    /// only redraws on save is the old behaviour, which is worth keeping when
    /// the new one cannot be had.
    ///
    /// Warning: **Closing this kills the preview.** The standalone `tinymist
    /// preview` treats the control socket going away as 「the editor left」 and
    /// shuts down (its log: `failed to receive message` → `graceful shutdown
    /// signal received`). That is the behaviour we want — the preview's life
    /// is the job's — but it means the socket must be held, not opened per
    /// message.
    control: Option<std::net::TcpStream>,
    /// **控制面在哪** —— 記着它纔接得回來。
    ///
    /// Warning: 只有那個 socket 的話，一斷就**這一場都沒有了**，而排版器還好好地跑着，
    /// 於是預覽從某一刻起悄悄不再跟着按鍵走，沒有任何跡象。
    control_at: Option<String>,
    /// 下一次可以重撥的時刻 —— 斷了不許每一幀撥一次。
    redial: Option<std::time::Instant>,
    /// 上一次告訴排版器的光標位置（緩衝區、行、字）。
    caret: Option<(u64, usize, usize)>,
    /// Which revision of which buffer was last pushed, so that a page that has
    /// not changed costs nothing.
    pushed: Option<(u64, u64)>,
    /// **[`Job::file`], made absolute** — the name the typesetter knows it by.
    ///
    /// Warning: **A relative path names nothing in its world.** `yumete s.typ` opens
    /// a buffer whose path is `s.typ`, and `updateMemoryFiles` carrying that
    /// name is read, matched against nothing, and dropped without a word — the
    /// pushes go out, the preview never moves, and both sides look healthy.
    /// `preview.rs` says the same.
    pub(crate) named: std::path::PathBuf,
}

/// Where the pid of a running typesetter is written.
///
/// A preview server holds a port and a few hundred megabytes, and it is killed
/// when the session ends — but only when the session ends *properly*. A panic,
/// a `SIGKILL`, a closed terminal window, and it is still there tomorrow, still
/// holding both, and nothing in the editor knows it exists. So the pid goes to
/// a file, and the next yumete to start looks.
fn server_note() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("yumete-preview-{}.pid", whose()))
}

/// Which user's file this is: two people on one machine do not share a pid.
fn whose() -> String {
    std::env::var("USER").unwrap_or_else(|_| "anon".to_string())
}

/// Remember that this process is running a typesetter, and which one.
///
/// **The name goes in beside the pid.** Adoption has to check that the pid is
/// still the program we started — a pid is reused, and killing whatever
/// inherited it would be far worse than leaving a server running — and a
/// check against the literal string `tinymist` would never adopt a preview
/// server declared in a project's own config (`[language.markdown]
/// preview`): exactly the orphan nobody would think to look for.
///
/// **Written without following a symlink.** The path is predictable and lives
/// in a directory anyone can write to, so the plain `fs::write` would happily
/// follow a link somebody left there and truncate the file at the other end.
fn note_the_server(pid: u32, program: &str) {
    let line = format!("{pid}\t{program}");
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let opened = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(server_note());
        if let Ok(mut file) = opened {
            let _ = file.write_all(line.as_bytes());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = std::fs::write(server_note(), line);
    }
}

/// Forget it: the server has been stopped.
pub(crate) fn forget_the_server() {
    let _ = std::fs::remove_file(server_note());
}

/// Kill a typesetter left behind by a session that ended badly.
///
/// **Checked before it is killed**, because a pid is reused: the process must
/// still be one of ours by name. A pid file naming something else — or nothing —
/// is simply removed. Returns what it did, for the status line.
#[cfg(unix)]
pub(crate) fn adopt_an_orphan() -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let note = server_note();
    // Read without following a link, for the same reason it is written that
    // way: the path is predictable and the directory is public.
    let mut wrote = String::new();
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&note)
        .ok()?
        .read_to_string(&mut wrote)
        .ok()?;
    let (pid, started) = match wrote.trim().split_once('\t') {
        Some((pid, program)) => (pid, program.to_string()),
        // A note from a version that wrote the pid alone.
        None => (wrote.trim(), "tinymist".to_string()),
    };
    let pid: u32 = pid.trim().parse().ok()?;
    let named = std::process::Command::new("ps")
        .args(["-p", &pid.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&named.stdout).trim().to_string();
    let _ = std::fs::remove_file(&note);
    // Still the program we started? `ps` gives a path for some programs and a
    // bare name for others, and the config may have named either.
    let started = std::path::Path::new(&started)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(started);
    if started.is_empty() || !name.ends_with(&started) {
        return None;
    }
    // SAFETY: a pid this process wrote down, checked to still be the program
    // we started, and SIGTERM, which is the polite one.
    let killed = unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == 0;
    killed.then(|| say!("preview.orphan-stopped", pid))
}

#[cfg(not(unix))]
pub(crate) fn adopt_an_orphan() -> Option<String> {
    let _ = std::fs::remove_file(server_note());
    None
}

impl Job {
    /// Start `tinymist preview`, watching its log for the address it opens on.
    fn typst(path: &std::path::Path) -> Result<Job, String> {
        Job::server(
            "tinymist",
            &[
                "preview".to_string(),
                "--no-open".to_string(),
                path.display().to_string(),
            ],
            path,
        )
    }

    /// Start a long-running program and watch its output for an address.
    ///
    /// **No shell**, and the arguments arrive already split — see
    /// `yumete_config::Runner::argv`. A server declared in a project's config
    /// is therefore a program with arguments, never a line somebody can hide a
    /// second command in.
    pub(crate) fn server(
        program: &str,
        args: &[String],
        file: &std::path::Path,
    ) -> Result<Job, String> {
        // Not the terminal's stdin: the editor's reader thread owns that, and
        // a server reading it would take keystrokes.
        let mut child = std::process::Command::new(program)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| {
                yumete_core::messages::could_not_start(program, &e)
                    .unwrap_or_else(|| say!("find.file-and-message", program, e))
            })?;
        note_the_server(child.id(), program);
        let (send, said) = std::sync::mpsc::channel();
        if let Some(log) = child.stderr.take() {
            std::thread::spawn(move || {
                use std::io::BufRead;
                let lines = std::io::BufReader::new(log).lines().map_while(Result::ok);
                let _ = send.send(server_addresses(lines));
            });
        }
        Ok(Job {
            what: Box::leak(program.to_string().into_boxed_str()),
            child,
            said,
            file: file.to_path_buf(),
            preview: 0,
            shown: None,
            control: None,
            control_at: None,
            redial: None,
            caret: None,
            pushed: None,
            named: std::fs::canonicalize(file)
                .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(file)),
        })
    }

    /// **Dial the control plane**, once its address is known.
    ///
    /// Best effort: a preview server that has no control plane — every one but
    /// tinymist, today — simply never gets a socket, and the feature is absent
    /// rather than broken.
    pub(crate) fn listen_in(&mut self, at: &str) {
        use std::io::{Read, Write};
        trace(&format!("dial {at}"));
        self.control_at = Some(at.to_string());
        let Ok(mut socket) = std::net::TcpStream::connect(at) else {
            trace("  cannot connect");
            return;
        };
        // The handshake is written and the answer read before anything else
        // goes down the wire: a frame sent to a server that has not upgraded
        // is read as HTTP and the connection is dropped.
        let key = yumete_core::preview::key(a_number());
        if socket
            .write_all(yumete_core::preview::handshake(at, &key).as_bytes())
            .is_err()
        {
            return;
        }
        let mut head = [0u8; 1024];
        let Ok(n) = socket.read(&mut head) else {
            return;
        };
        let head = String::from_utf8_lossy(&head[..n]).to_string();
        if !yumete_core::preview::accepted(&head) {
            trace(&format!("  refused: {:?}", head.lines().next()));
            return;
        }
        trace("  upgraded");
        // Warning: **Nobody reads this socket again, so nobody may block on it.**
        // The server talks back — compile status, the outline, a scroll
        // request — and a socket whose buffer fills would wedge *it*, which is
        // the same lesson the language server's stderr taught (`server.rs`).
        // Non-blocking plus a drainer thread would be the full answer; for now
        // the writes are what matter and the reads are thrown away by a thread
        // that ends when the socket closes.
        if let Ok(sink) = socket.try_clone() {
            std::thread::spawn(move || {
                let mut sink = sink;
                let mut bin = [0u8; 8192];
                while matches!(sink.read(&mut bin), Ok(n) if n > 0) {}
            });
        }
        self.control = Some(socket);
    }

    /// **Hand the typesetter what the buffer says now**, without saving it.
    ///
    /// Silent when there is no socket, when the text has not moved, or when
    /// the write fails — a preview is a convenience, and none of its failures
    /// are worth a line on a status bar that the writing needs.
    /// **這一版要不要推？**
    ///
    /// Warning: **問在把整份正文變成字串之前。** 這一句若在 `push` 裏面，呼叫方
    /// 每一幀就得先 `rope().to_string()` 再問——一章三百 KB 的稿子，**每一幀複製一
    /// 遍**，而九成九的幀正文根本沒動。
    pub(crate) fn wants(&self, version: (u64, u64)) -> bool {
        if self.pushed == Some(version) {
            return false;
        }
        self.control.is_some() || self.can_redial()
    }

    /// 斷了之後，這一刻可不可以再撥一次。
    fn can_redial(&self) -> bool {
        self.control_at.is_some()
            && self
                .redial
                .is_some_and(|when| std::time::Instant::now() >= when)
    }

    /// 斷了就接回來 —— 接上了回 `true`。
    ///
    /// Warning: **兩秒一次，不是每一幀一次。** 排版器真的關掉之後，每按一個鍵撥一次
    /// TCP 是打字時看得見的頓。
    fn redial(&mut self) -> bool {
        if self.control.is_some() {
            return true;
        }
        if !self.can_redial() {
            return false;
        }
        let Some(at) = self.control_at.clone() else {
            return false;
        };
        self.redial = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        trace("redial");
        self.listen_in(&at);
        // 接回來了就當沒推過：那一頭的虛擬檔案系統是新的。
        if self.control.is_some() {
            self.pushed = None;
            self.caret = None;
        }
        self.control.is_some()
    }

    pub(crate) fn push(&mut self, path: &std::path::Path, text: &str, version: (u64, u64)) {
        use std::io::Write;
        if self.pushed == Some(version) {
            return;
        }
        if !self.redial() {
            trace("push: no socket");
            return;
        }
        let Some(socket) = self.control.as_mut() else {
            trace("push: no socket");
            return;
        };
        let said = yumete_core::preview::update_memory_files(path, text);
        let frame = yumete_core::preview::frame(&said, mask());
        trace(&format!("push {} bytes of {}", frame.len(), path.display()));
        match socket.write_all(&frame) {
            Ok(()) => self.pushed = Some(version),
            // 排版器走了，或者正在走。放掉這個 socket——但**記着地址**，過兩秒
            // 再撥一次：它可能只是重啓了一下。
            Err(_) => {
                self.control = None;
                self.redial = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            }
        }
    }

    /// **光標在這裏** —— 預覽跟着走。
    ///
    /// Warning: **這一支是開這條 socket 的理由之一**，要真有人叫它——寫好了而沒接上
    /// 就是死代碼，預覽悄悄不再跟着按鍵走。
    ///
    /// 光標不動就不說：一幀一條的話那是每秒幾十次無謂的往返。
    pub(crate) fn look_at(&mut self, path: &std::path::Path, where_to: (u64, usize, usize)) {
        use std::io::Write;
        if self.caret == Some(where_to) || self.control.is_none() {
            return;
        }
        let (_, line, character) = where_to;
        let said = yumete_core::preview::panel_scroll_to(path, line, character);
        let frame = yumete_core::preview::frame(&said, mask());
        if let Some(socket) = self.control.as_mut() {
            match socket.write_all(&frame) {
                Ok(()) => self.caret = Some(where_to),
                Err(_) => {
                    self.control = None;
                    self.redial =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
                }
            }
        }
    }
}

/// **What crossed the control plane, when `YUMETE_PREVIEW_TRACE` names a file.**
///
/// The same bargain [`crate::server::trace`] makes for the language server: a
/// preview that does not redraw looks exactly like a preview that was never
/// told, and the only thing that tells them apart is whether the message went
/// out. Off unless asked for.
fn trace(what: &str) {
    let Some(path) = std::env::var_os("YUMETE_PREVIEW_TRACE") else {
        return;
    };
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{what}");
    }
}

/// Four bytes that vary — all a websocket mask has to be on a loopback socket
/// we opened ourselves. See [`yumete_core::preview::frame`].
fn mask() -> [u8; 4] {
    (a_number() as u32).to_ne_bytes()
}

/// Something different every time, without a `rand` dependency: the clock, and
/// the address of a fresh allocation for the case where two calls land in the
/// same nanosecond.
fn a_number() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let here = Box::into_raw(Box::new(0u8));
    // Safety: the pointer came from `Box::into_raw` one line above and has not
    // been used for anything but its own value.
    unsafe { drop(Box::from_raw(here)) };
    now ^ (here as u128).rotate_left(64)
}

/// **Which of the addresses a preview server prints is the page.**
///
/// `tinymist preview` 開**兩個**端口，而先印出來的那個不是頁面：
///
/// ```text
/// preview server listening on http://127.0.0.1:23626
/// Control panel server listening on: 127.0.0.1:23626
/// preview server listening on http://127.0.0.1:23625
/// Data plane server listening on: 127.0.0.1:23625
/// Static file server listening on: 127.0.0.1:23625
/// ```
///
/// `curl` 過兩個：**23626 對 `GET /` 什麽都不回**，23625 回的纔是
/// `<!doctype html>`。取第一個 `http://` 就收工的話，瀏覽器打開的是控制面
/// 板——一張空白頁，而且看起來像「預覽壞了」。
///
/// 判準用**它自己說的那句話**（「端着靜態文件的那一個」），不用「第二個」：次序
/// 是那個程序的實現細節，說法是它的接口。Warning: 那一行**自己不帶 `http://`**，它寫
/// 的是 `… listening on: 127.0.0.1:23625`，所以地址是拼出來的。
///
/// 認不出來就退回第一個地址——對別的預覽服務器（`:preview` 是每個語言自己配的）
/// 總比什麽都不開強。
/// **Both of the addresses a preview server prints**, from one pass.
///
/// The page is what the browser opens. The control plane is a **websocket the
/// editor talks on** — see [`yumete_core::preview`] — and the two are found
/// together because they are printed together, by the same program, in the
/// same handful of lines.
///
/// Warning: **The control line comes first.** In the log above it is line two and the
/// static file server is line five, so one pass that remembers the control
/// address and stops at the page address gets both. Stopping matters: the
/// iterator is a live pipe, and reading it to the end would mean reading until
/// the typesetter exits.
#[derive(Default)]
pub(crate) struct Addresses {
    /// `http://…` — what the browser is pointed at.
    pub(crate) page: Option<String>,
    /// `127.0.0.1:…` — host and port, no scheme: it is dialled, not fetched.
    pub(crate) control: Option<String>,
}

pub(crate) fn server_addresses(lines: impl Iterator<Item = String>) -> Addresses {
    let mut first: Option<String> = None;
    let mut control: Option<String> = None;
    for line in lines {
        if let Some(rest) = line.split("Control panel server listening on:").nth(1) {
            let at = rest.trim();
            if !at.is_empty() {
                control = Some(at.to_string());
            }
        }
        if let Some(rest) = line.split("Static file server listening on:").nth(1) {
            let at = rest.trim();
            if !at.is_empty() {
                return Addresses {
                    page: Some(format!("http://{at}")),
                    control,
                };
            }
        }
        if let Some(at) = line.find("http://") {
            let url: String = line[at..]
                .chars()
                .take_while(|c| !c.is_whitespace())
                .collect();
            first.get_or_insert(url);
        }
    }
    Addresses {
        page: first,
        control,
    }
}

/// **What the browser shows now**: the preview, by its tab's id, and its
/// document — of the typesetter running, or of the Markdown page written.
fn in_the_browser(
    job: &Option<Job>,
    md_page: &Option<MdPage>,
) -> Option<(u64, std::path::PathBuf)> {
    job.as_ref()
        .map(|running| (running.preview, running.file.clone()))
        .or_else(|| {
            md_page
                .as_ref()
                .map(|page| (page.preview, page.main.clone()))
        })
}

/// **Make the browser show what the editor says it shows**
/// (`:preview-browser`, and a window that could not be drawn): start what
/// serves the preview, start it again on the new document when the
/// following preview moved, stop it when the browser is to show nothing.
/// The Markdown page is written again as its document changes. `why`, when
/// a window could not be drawn, is said once the browser shows the preview
/// in its place.
pub(crate) fn follow_in_the_browser(
    editor: &mut Editor,
    config: &Config,
    job: &mut Option<Job>,
    md_page: &mut Option<MdPage>,
    why: &mut Option<String>,
) {
    let want = editor.browser_preview();
    if want.as_ref().map(|(id, _, main)| (*id, main.clone())) != in_the_browser(job, md_page) {
        // The page open in the browser, which follows to the next document
        // by itself when that is served at the same address.
        let shown = editor.preview_at().map(str::to_string);
        let stopped = stop_the_browser_preview(editor, job, md_page);
        match want {
            Some((id, kind, main)) => {
                let target = BrowserTarget {
                    preview: id,
                    path: &main,
                    syntax: kind.syntax(),
                    shown,
                };
                match start_the_browser_preview(editor, config, job, md_page, target) {
                    true => {
                        if let Some(why) = why.take() {
                            editor.set_status(say!("preview.in-the-browser", why));
                        }
                    }
                    false => {
                        editor.stop_the_browser();
                        // A preview opened only to be shown in the browser
                        // goes with it.
                        if why.take().is_some() && !editor.preview_on_screen(id) {
                            editor.close_preview(id);
                        }
                    }
                }
            }
            None => {
                if let Some(what) = stopped {
                    editor.set_status(say!("preview.stopped", what));
                }
            }
        }
    }
    if let Some(page) = md_page.as_mut() {
        page.follow(editor);
    }
}

/// Stop what serves the browser's preview; the typesetter's name, when one
/// was running.
fn stop_the_browser_preview(
    editor: &mut Editor,
    job: &mut Option<Job>,
    md_page: &mut Option<MdPage>,
) -> Option<&'static str> {
    let mut stopped = None;
    if let Some(mut running) = job.take() {
        let _ = running.child.kill();
        let _ = running.child.wait();
        forget_the_server();
        stopped = Some(running.what);
    }
    if let Some(page) = md_page.take() {
        page.remove();
    }
    editor.set_preview_at(None);
    stopped
}

/// **What the browser is to show**: a preview, by its tab's id, its
/// document and the document's syntax, and the address the browser has
/// open already, if any.
struct BrowserTarget<'a> {
    preview: u64,
    path: &'a std::path::Path,
    syntax: yumete_core::syntax::Syntax,
    shown: Option<String>,
}

/// **The browser's preview of `target`**: the typesetter in the background
/// for Typst, its address arriving on a later turn of the loop; for
/// Markdown, the export written to a page the browser reloads by itself
/// ([`MdPage`]). Whether it started; the status line says what happened
/// either way.
fn start_the_browser_preview(
    editor: &mut Editor,
    config: &Config,
    job: &mut Option<Job>,
    md_page: &mut Option<MdPage>,
    target: BrowserTarget,
) -> bool {
    let BrowserTarget {
        preview,
        path,
        syntax,
        shown,
    } = target;
    // **What the config says, if it says anything.** The
    // typesetter for a language is a fact about the
    // reader's machine, not about the editor — see
    // `yumete_config::Runner`. The built-in tinymist below
    // is what happens when nobody has said otherwise.
    let declared = config
        .language
        .get(syntax.name())
        .and_then(|verbs| verbs.get("preview"))
        .filter(|r| r.kind == yumete_config::RunKind::Server);
    if let Some(runner) = declared {
        let file = path.display().to_string();
        match runner
            .argv(&file)
            .and_then(|argv| argv.split_first().map(|(p, a)| (p.clone(), a.to_vec())))
        {
            Some((program, args)) => match Job::server(&program, &args, path) {
                Ok(mut started) => {
                    editor.set_status(say!("preview.starting", program));
                    started.preview = preview;
                    started.shown = shown;
                    *job = Some(started);
                    return true;
                }
                Err(why) => editor.set_status(why),
            },
            None => editor.set_status(say!("command.broken-line", runner.run)),
        }
        return false;
    }
    match syntax {
        yumete_core::syntax::Syntax::Typst => match Job::typst(path) {
            Ok(mut started) => {
                editor.set_status(say!("preview.typst-starting"));
                started.preview = preview;
                started.shown = shown;
                *job = Some(started);
                true
            }
            Err(why) => {
                editor.set_status(why);
                false
            }
        },
        // Markdown has no server to run: the export *is* the
        // preview, written again as the document changes.
        yumete_core::syntax::Syntax::Markdown => match MdPage::start(editor, preview, path) {
            Ok(page) => {
                let url = page.page.display().to_string();
                // The page open already reloads itself onto the next document.
                if shown.as_deref() != Some(url.as_str()) {
                    show(&url);
                }
                editor.set_preview_at(Some(url.clone()));
                editor.set_status(say!("preview.made", url));
                *md_page = Some(page);
                true
            }
            Err(err) => {
                editor.set_status(say!("preview.failed", err));
                false
            }
        },
        // Nothing to typeset: a file with no markup is
        // already what it is going to look like, and a
        // `:diff` listing is a report about two of them.
        yumete_core::syntax::Syntax::Text
        | yumete_core::syntax::Syntax::Diff
        | yumete_core::syntax::Syntax::Code(_) => {
            editor.set_status(say!("preview.nothing-to-preview"));
            false
        }
    }
}

/// How long the typing has to be still before the browser's Markdown page
/// is written again.
const MD_PAGE_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// **The browser's Markdown preview.**
///
/// The document's HTML export, as `:export html` makes it, written to a
/// page of its own in the temporary folder, and written again once the
/// typing has been still and whenever the following preview moves to
/// another document. **No server**: the browser reads the files. A short
/// script in the page loads a stamp file beside it every 700 ms and reloads
/// the page when the stamp is no longer the one it was written with — a
/// script element, since a page opened from a file may load a script from
/// beside it but may not fetch one.
pub(crate) struct MdPage {
    /// The preview it shows, by its tab's id.
    preview: u64,
    /// The document.
    main: std::path::PathBuf,
    /// The page, and the stamp file its script loads.
    pub(crate) page: std::path::PathBuf,
    pub(crate) stamp: std::path::PathBuf,
    /// Which revision of which buffer was written last.
    written: Option<(u64, u64)>,
    /// When a newer one was first seen.
    pub(crate) changed: Option<std::time::Instant>,
    /// How many times the page was written: the stamp.
    count: u64,
}

impl MdPage {
    /// Write the page of `main` for the first time.
    pub(crate) fn start(
        editor: &Editor,
        preview: u64,
        main: &std::path::Path,
    ) -> Result<MdPage, String> {
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let mut page = MdPage {
            preview,
            main: main.to_path_buf(),
            page: dir.join(format!("yumete-preview-{pid}.html")),
            stamp: dir.join(format!("yumete-preview-{pid}.js")),
            written: None,
            changed: None,
            count: 0,
        };
        page.write(editor)?;
        Ok(page)
    }

    /// Write the page, and the stamp that tells the open page to reload.
    fn write(&mut self, editor: &Editor) -> Result<(), String> {
        self.count += 1;
        let stamp = format!("{}-{}", std::process::id(), self.count);
        let html = editor.html_of(&self.main).map_err(|e| e.to_string())?;
        let html = String::from_utf8_lossy(&html);
        let name = self
            .stamp
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let html = with_reload(&html, &name, &stamp);
        std::fs::write(&self.page, html).map_err(|e| e.to_string())?;
        std::fs::write(&self.stamp, format!("window.yumeteStamp = \"{stamp}\";\n"))
            .map_err(|e| e.to_string())?;
        self.written = editor.revision_of(&self.main);
        Ok(())
    }

    /// **One turn**: the page written again once the document's buffer has
    /// changed and the typing has been still.
    pub(crate) fn follow(&mut self, editor: &mut Editor) {
        let now = editor.revision_of(&self.main);
        if now == self.written {
            self.changed = None;
            return;
        }
        let since = *self.changed.get_or_insert_with(std::time::Instant::now);
        if since.elapsed() >= MD_PAGE_SETTLE {
            self.changed = None;
            if let Err(why) = self.write(editor) {
                editor.set_status(say!("preview.failed", why));
                self.written = now;
            }
        }
    }

    /// How long the loop may sleep before the page is due to be written.
    pub(crate) fn due_in(&self) -> Option<std::time::Duration> {
        self.changed.map(|since| {
            MD_PAGE_SETTLE
                .saturating_sub(since.elapsed())
                .max(std::time::Duration::from_millis(1))
        })
    }

    /// Take the page and its stamp away.
    pub(crate) fn remove(self) {
        let _ = std::fs::remove_file(&self.page);
        let _ = std::fs::remove_file(&self.stamp);
    }
}

/// **`html` with the script that reloads it** when the stamp file `stamp`
/// beside it says anything but `seen`: before `</body>`, or at the end.
fn with_reload(html: &str, stamp: &str, seen: &str) -> String {
    let script = format!(
        "<script>(function () {{ var seen = \"{seen}\"; setInterval(function () {{ \
         var s = document.createElement('script'); s.src = '{stamp}?' + Date.now(); \
         s.onload = function () {{ s.remove(); if (window.yumeteStamp && window.yumeteStamp !== seen) location.reload(); }}; \
         s.onerror = function () {{ s.remove(); }}; document.head.appendChild(s); }}, 700); }})();</script>\n"
    );
    match html.rfind("</body>") {
        Some(at) => format!("{}{script}{}", &html[..at], &html[at..]),
        None => format!("{html}{script}"),
    }
}

/// Open a URL or a file the way the platform opens things.
pub(crate) fn show(target: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    // Warning: **no terminal at all**, stdin included: the opener runs while
    // the editor holds the screen, and anything it printed would sit under
    // later frames (see `photograph_command`).
    let _ = std::process::Command::new(opener)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

#[cfg(test)]
mod preview_wire {
    use super::*;

    /// 一個什麽都不做的 `Job`，只為了問它那幾個判斷。
    fn idle() -> Job {
        let (_tx, rx) = std::sync::mpsc::channel();
        Job {
            what: "test",
            child: std::process::Command::new("true")
                .spawn()
                .expect("`true` 跑得起來"),
            said: rx,
            file: std::path::PathBuf::from("/nowhere/a.typ"),
            preview: 0,
            shown: None,
            named: std::path::PathBuf::from("/nowhere/a.typ"),
            control: None,
            control_at: None,
            redial: None,
            caret: None,
            pushed: None,
        }
    }

    /// **沒有 socket 也沒有地址，就不要把整份稿子變成字串。**
    ///
    /// Warning: 這一條守的是一個看不見的開銷：`rope().to_string()` 若無條件跑在
    /// `wants` 之前，一章三百 KB 的稿子**每一幀複製一遍**，而九成九的幀正文沒動。
    /// 判準是「問得出要不要推」，而不是「推的時候發現不用推」。
    #[test]
    fn nothing_to_push_into_costs_nothing() {
        let job = idle();
        assert!(!job.wants((1, 1)), "沒有 socket 也沒有地址");
    }

    /// 同一版不推第二遍；換了一版纔推。
    #[test]
    fn the_same_revision_is_not_pushed_twice() {
        let mut job = idle();
        // 裝作接上了：有地址、而且已經可以撥。
        job.control_at = Some("127.0.0.1:1".to_string());
        job.redial = Some(std::time::Instant::now());
        assert!(job.wants((1, 7)), "沒推過");
        job.pushed = Some((1, 7));
        assert!(!job.wants((1, 7)), "推過了");
        assert!(job.wants((1, 8)), "改了一個字");
        assert!(job.wants((2, 7)), "換了一個緩衝區");
    }

    /// **斷了之後兩秒纔撥一次，不是每一幀撥一次。**
    ///
    /// Warning: 每按一個鍵撥一次 TCP，在排版器真的關掉之後是打字時看得見的頓。
    #[test]
    fn a_dropped_socket_is_redialled_on_a_clock_not_every_frame() {
        let mut job = idle();
        job.control_at = Some("127.0.0.1:1".to_string());
        job.redial = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
        assert!(!job.can_redial(), "還沒到點");
        assert!(!job.wants((1, 1)), "沒到點就別造字串");
        job.redial = Some(std::time::Instant::now());
        assert!(job.can_redial(), "到點了");
    }

    /// 地址記着纔接得回來 —— 沒記地址的時候撥不了。
    #[test]
    fn without_an_address_there_is_nothing_to_redial() {
        let mut job = idle();
        job.redial = Some(std::time::Instant::now());
        assert!(!job.can_redial());
    }
}
