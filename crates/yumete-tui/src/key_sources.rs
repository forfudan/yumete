//! **Where keys come from**, for the two hints an unbound key may give
//! (`yumete_core::KeySources`): which terminal's Option key types symbols,
//! and whether another input method's text could be switched aside.

use yumete_config::OtherImePolicy;
use yumete_core::{KeySources, OptionSetting};

/// What this machine and this terminal answer, under `[ime] others`.
pub fn of(others: OtherImePolicy) -> KeySources {
    sources(others, |name| std::env::var(name).ok())
}

/// [`of`], with the environment read through `var`. The input-method hint
/// is for macOS and Linux, where `others` can switch, and **never over
/// SSH**, where the input method is the other machine's.
fn sources(others: OtherImePolicy, var: impl Fn(&str) -> Option<String>) -> KeySources {
    let remote = var("SSH_CONNECTION").is_some() || var("SSH_TTY").is_some();
    KeySources {
        option_layer: cfg!(target_os = "macos").then(|| terminal_from(&var)),
        other_ime: (others == OtherImePolicy::Off && cfg!(unix) && !remote)
            .then_some(crate::system_ime::others_in_front as fn() -> bool),
    }
}

/// **The terminal, from its environment**, and the setting in it that makes
/// Option send Alt.
///
/// `TERM_PROGRAM` first, which names the terminal outright; under tmux it
/// names tmux, so the variables a terminal sets in every shell it starts
/// come after it, and `TERM` last.
pub(crate) fn terminal_from(var: impl Fn(&str) -> Option<String>) -> OptionSetting {
    let named = |terminal, setting| OptionSetting::Named { terminal, setting };
    let ghostty = named("Ghostty", "macos-option-as-alt = true");
    let kitty = named("kitty", "macos_option_as_alt yes");
    let wezterm = named(
        "WezTerm",
        "send_composed_key_when_{left,right}_alt_is_pressed = false",
    );
    let alacritty = named("Alacritty", "[window] option_as_alt = \"Both\"");
    let is = |name: &str| var(name).is_some_and(|value| !value.is_empty());
    match var("TERM_PROGRAM").as_deref() {
        Some("ghostty") => return ghostty,
        Some("WezTerm") => return wezterm,
        Some("iTerm.app") => return named("iTerm2", "Profiles › Keys › Option key: Esc+"),
        Some("Apple_Terminal") => {
            return named("Terminal", "Profiles › Keyboard › Use Option as Meta key")
        }
        _ => {}
    }
    if is("GHOSTTY_RESOURCES_DIR") {
        return ghostty;
    }
    if is("KITTY_WINDOW_ID") {
        return kitty;
    }
    if is("WEZTERM_PANE") || is("WEZTERM_EXECUTABLE") {
        return wezterm;
    }
    if is("ALACRITTY_WINDOW_ID") || is("ALACRITTY_SOCKET") || is("ALACRITTY_LOG") {
        return alacritty;
    }
    match var("TERM").as_deref() {
        Some("xterm-ghostty") => ghostty,
        Some("xterm-kitty") => kitty,
        Some("alacritty") => alacritty,
        Some("wezterm") => wezterm,
        _ => OptionSetting::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(vars: &[(&str, &str)]) -> Option<&'static str> {
        match terminal_from(|name| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        }) {
            OptionSetting::Named { terminal, .. } => Some(terminal),
            OptionSetting::Unknown => None,
        }
    }

    /// Each terminal is told by what it sets, `TERM_PROGRAM` first and
    /// what survives tmux after it.
    #[test]
    fn a_terminal_is_told_by_its_environment() {
        assert_eq!(terminal(&[("TERM_PROGRAM", "ghostty")]), Some("Ghostty"));
        assert_eq!(terminal(&[("TERM_PROGRAM", "WezTerm")]), Some("WezTerm"));
        assert_eq!(terminal(&[("TERM_PROGRAM", "iTerm.app")]), Some("iTerm2"));
        assert_eq!(
            terminal(&[("TERM_PROGRAM", "Apple_Terminal")]),
            Some("Terminal")
        );
        assert_eq!(
            terminal(&[("TERM_PROGRAM", "tmux"), ("KITTY_WINDOW_ID", "3")]),
            Some("kitty")
        );
        assert_eq!(
            terminal(&[("TERM_PROGRAM", "tmux"), ("ALACRITTY_WINDOW_ID", "1")]),
            Some("Alacritty")
        );
        assert_eq!(terminal(&[("TERM", "xterm-ghostty")]), Some("Ghostty"));
        assert_eq!(terminal(&[("TERM", "xterm-256color")]), None);
        assert_eq!(terminal(&[]), None);
    }

    /// `others` set, or a session over SSH, gives no input-method hint.
    #[test]
    fn the_input_method_hint_waits_for_others_off_and_no_ssh() {
        let none = |_: &str| None;
        assert!(sources(OtherImePolicy::Aside, none).other_ime.is_none());
        assert!(sources(OtherImePolicy::AsideAndBack, none)
            .other_ime
            .is_none());
        assert_eq!(
            sources(OtherImePolicy::Off, none).other_ime.is_some(),
            cfg!(unix)
        );
        let ssh = |name: &str| (name == "SSH_TTY").then(|| "/dev/ttys009".to_string());
        assert!(sources(OtherImePolicy::Off, ssh).other_ime.is_none());
        let ssh =
            |name: &str| (name == "SSH_CONNECTION").then(|| "10.0.0.2 1 10.0.0.3 22".to_string());
        assert!(sources(OtherImePolicy::Off, ssh).other_ime.is_none());
        // Option is a macOS question only.
        assert_eq!(
            sources(OtherImePolicy::Off, none).option_layer.is_some(),
            cfg!(target_os = "macos")
        );
    }
}
