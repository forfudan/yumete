/// **The programs the system clipboard is read with**, tried in this order;
/// `ye --health` names the first one installed.
pub const CLIPBOARD_READERS: &[(&str, &[&str])] = &[
    ("pbpaste", &[]),
    ("wl-paste", &["--no-newline"]),
    ("xclip", &["-selection", "clipboard", "-o"]),
    ("xsel", &["--clipboard", "--output"]),
];

/// What the system clipboard holds, asked of the platform.
///
/// Writing goes out through the terminal itself (OSC 52), which works over ssh
/// and inside tmux. Reading cannot: almost every terminal refuses an OSC 52
/// read, and rightly — it would let any program on the far end of a pipe empty
/// your clipboard into a file. So this asks the machine the editor is running
/// on, and says so plainly when there is nothing to ask.
pub(crate) fn read_clipboard() -> Option<String> {
    for &(program, args) in CLIPBOARD_READERS {
        if let Ok(out) = std::process::Command::new(program).args(args).output() {
            if out.status.success() {
                return String::from_utf8(out.stdout).ok();
            }
        }
    }
    None
}

/// What is said when [`read_clipboard`] finds nothing to ask.
pub(crate) fn clipboard_unreadable() -> String {
    "cannot read the system clipboard here — ⌘V pastes into the terminal".to_string()
}
