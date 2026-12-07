//! **`ye --health [what]`** — helix's `hx --health`: what this machine has of
//! what the editor reaches for, as plain text, and the editor never opens.
//!
//! The question it answers is 「why does this not work here」 before anybody
//! has to guess: a config that does not read, a language server the editor
//! looks for under a name that is not installed, a `typst` that is not on the
//! `PATH`, an input method with no tables. Each answer is what the editor
//! itself would find — the same config load, the same search for a server,
//! the same search for a table — so the page cannot disagree with the editor.
//!
//! `what` is helix's categories, `clipboard`, `languages` and `all`, or one
//! language's name.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use yumete_core::say;

/// Run it: print, and answer the exit status.
pub fn run(
    what: Option<&str>,
    force_language: Option<yumete_core::messages::Language>,
) -> ExitCode {
    let here = std::env::current_dir().unwrap_or_default();
    let root = yumete_core::editor::book_root_of(&here);
    let (config, problems) = yumete_config::Config::load_reporting_from(&root);
    if let Some(language) =
        force_language.or_else(|| yumete_core::messages::Language::parse(&config.editor.language))
    {
        yumete_core::messages::set_language(language);
    }
    if !config.ime.data_dirs.is_empty() {
        yumete_config::set_data_dirs(config.ime.data_dirs.clone());
    }
    let which = |_language: &str, command: &str| yumete_tui::server::where_is(command, &here);
    // Git, typst, pandoc and the clipboard readers are run by name alone.
    let on_path = |_language: &str, command: &str| yumete_tui::server::where_on_path(command);
    let out = match what.unwrap_or("all") {
        "all" => {
            let mut out = setup(&root, &problems);
            out.push('\n');
            out.push_str(&clipboard(&on_path));
            out.push('\n');
            out.push_str(&tools(&on_path));
            out.push('\n');
            out.push_str(&tables());
            out.push('\n');
            out.push_str(&languages(&config, None, &which));
            out
        }
        "clipboard" => clipboard(&on_path),
        "languages" => languages(&config, None, &which),
        // `text` has no entry of its own, and `[lsp."*"]` serves it.
        language
            if config.lsp.contains_key(language)
                || (language == "text" && !config.servers(language).is_empty()) =>
        {
            languages(&config, Some(language), &which)
        }
        other => {
            eprintln!("{}", say!("cli.health-no-such-language", other));
            return ExitCode::from(2);
        }
    };
    print!("{out}");
    ExitCode::SUCCESS
}

/// A found program's line, or the line saying it is not on the `PATH`.
fn found_line(command: &str, found: Option<PathBuf>) -> String {
    match found {
        Some(path) => format!("✓ {command}: {}", path.display()),
        None => format!("✘ {}", say!("cli.health-not-on-path", command)),
    }
}

/// The files: config (and whether it reads), project config, data, log.
fn setup(root: &Path, problems: &[String]) -> String {
    let mut out = String::new();
    let global = yumete_config::config_dir().join("config.toml");
    let state = match (global.is_file(), problems.is_empty()) {
        (false, _) => say!("cli.health-config-missing"),
        (true, true) => say!("cli.health-config-reads"),
        (true, false) => String::new(),
    };
    let _ = writeln!(
        out,
        "{} {state}",
        say!("cli.health-config", global.display())
    );
    let local = yumete_config::local_config_path(root)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| say!("cli.health-none"));
    let _ = writeln!(out, "{}", say!("cli.health-project-config", local));
    // What would not read is said whichever file it is in: each problem
    // names its own file.
    for problem in problems {
        let _ = writeln!(out, "  ✘ {problem}");
    }
    let data = yumete_config::data_dir();
    let _ = writeln!(out, "{}", say!("cli.health-data", data.display()));
    let log = data.join("yumete.log");
    let logged = match log.is_file() {
        true => String::new(),
        false => format!(" {}", say!("cli.health-log-empty")),
    };
    let _ = writeln!(out, "{}{logged}", say!("cli.health-log", log.display()));
    out
}

/// helix's 「System clipboard provider」: writing goes through the terminal,
/// so what can differ between machines is only the reading.
fn clipboard(which: &dyn Fn(&str, &str) -> Option<PathBuf>) -> String {
    let readers = yumete_tui::CLIPBOARD_READERS;
    let found = readers
        .iter()
        .find_map(|(program, _)| which("", program).map(|_| *program));
    let line = match found {
        Some(program) => say!("cli.health-clipboard", program),
        None => {
            let names: Vec<&str> = readers.iter().map(|(program, _)| *program).collect();
            say!("cli.health-clipboard-unreadable", names.join(", "))
        }
    };
    format!("{line}\n")
}

/// The programs a feature runs, and what each is for.
fn tools(which: &dyn Fn(&str, &str) -> Option<PathBuf>) -> String {
    let mut out = format!("{}\n", say!("cli.health-tools"));
    for (command, for_what) in [
        ("git", say!("cli.health-git")),
        ("typst", say!("cli.health-typst")),
        ("pandoc", say!("cli.health-pandoc")),
    ] {
        let _ = writeln!(
            out,
            "  {}  {for_what}",
            found_line(command, which("", command))
        );
    }
    out
}

/// Each input-method scheme, and where its table would come from.
fn tables() -> String {
    let dirs = yumete_config::data_search_dirs();
    yumete_ime::discover(&dirs);
    let mut out = format!("{}\n", say!("cli.health-ime"));
    for scheme in yumete_ime::Scheme::all() {
        let name = scheme.factory_name().unwrap_or_else(|| scheme.found_name());
        let name = match name.is_empty() {
            true => scheme.tag().to_string(),
            false => format!("{name} ({})", scheme.tag()),
        };
        let line = match yumete_ime::table_found(scheme, &dirs) {
            Some(yumete_ime::TableFound::Disk(path)) => format!("✓ {name}: {}", path.display()),
            Some(yumete_ime::TableFound::Carried) => format!(
                "✓ {name}: {}",
                say!(
                    "cli.health-ime-carried",
                    yumete_ime::builtin_version().unwrap_or("?")
                )
            ),
            None => format!("✘ {name}: {}", say!("cli.health-ime-missing")),
        };
        let _ = writeln!(out, "  {line}");
    }
    out
}

/// Each language's servers, found or not; one language's alone when named.
fn languages(
    config: &yumete_config::Config,
    only: Option<&str>,
    which: &dyn Fn(&str, &str) -> Option<PathBuf>,
) -> String {
    let mut out = match only {
        Some(language) => format!("{}\n", say!("cli.health-lsp-for", language)),
        None => format!("{}\n", say!("cli.health-lsp")),
    };
    let mut names: Vec<&str> = config
        .lsp
        .keys()
        .map(String::as_str)
        .filter(|l| only.is_none_or(|o| o == *l))
        .collect();
    // A language with no entry of its own that `[lsp."*"]` still serves,
    // such as `text`.
    if let Some(only) = only.filter(|o| !config.lsp.contains_key(*o)) {
        names.push(only);
    }
    names.sort();
    for language in names {
        // One language named: what runs for it, `[lsp."*"]` included. The
        // whole list gives `[lsp."*"]` its own rows below instead of a copy
        // under every language.
        let servers: Vec<&yumete_config::Server> = match only {
            Some(_) => config.servers(language),
            None => config.lsp[language]
                .iter()
                .filter(|s| !s.command.is_empty())
                .collect(),
        };
        let lead = match only {
            Some(_) => String::new(),
            None => format!("{language}  "),
        };
        if servers.is_empty() {
            let _ = writeln!(out, "  {lead}{}", say!("cli.health-lsp-none"));
        }
        for server in servers {
            let _ = writeln!(
                out,
                "  {lead}{}",
                found_line(&server.command, which(language, &server.command))
            );
        }
    }
    if only.is_none() {
        let every = yumete_config::EVERY_LANGUAGE;
        for one in config
            .every_language
            .iter()
            .filter(|o| !o.server.command.is_empty())
        {
            let command = &one.server.command;
            let _ = writeln!(
                out,
                "  {every}  {}",
                found_line(command, which(every, command))
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(language: &str, commands: &[&str]) -> yumete_config::Config {
        let mut lsp = std::collections::HashMap::new();
        lsp.insert(
            language.to_string(),
            commands
                .iter()
                .map(|c| yumete_config::Server {
                    command: c.to_string(),
                    ..Default::default()
                })
                .collect(),
        );
        yumete_config::Config {
            lsp,
            ..Default::default()
        }
    }

    /// **Found and not found, each on its own line, under its language**:
    /// the lookup is handed in, so the test asks the rule and not what this
    /// machine has installed. The words are left alone — the language they
    /// are said in is the process's, and other tests run beside this one.
    #[test]
    fn a_language_lists_each_server_and_whether_it_is_found() {
        let config = config_with("python", &["fastcheck", "slowcheck"]);
        let which = |_: &str, command: &str| {
            (command == "fastcheck").then(|| PathBuf::from("/opt/bin/fastcheck"))
        };
        let said = languages(&config, None, &which);
        assert!(
            said.contains("\n  python  ✓ fastcheck: /opt/bin/fastcheck\n"),
            "{said}"
        );
        let missing = said
            .lines()
            .find(|l| l.contains("slowcheck"))
            .expect("a line for it");
        assert!(missing.starts_with("  python  ✘ "), "{said}");
        // Named alone, the rows drop the language: the heading says it.
        let alone = languages(&config, Some("python"), &which);
        assert!(
            alone.lines().next().is_some_and(|l| l.contains("python")),
            "{alone}"
        );
        assert!(
            alone.contains("\n  ✓ fastcheck: /opt/bin/fastcheck\n"),
            "{alone}"
        );
    }

    /// An entry turned off (an empty command) still has a line.
    #[test]
    fn a_language_turned_off_still_has_its_line() {
        let config = config_with("markdown", &[""]);
        let said = languages(&config, None, &|_: &str, _: &str| None);
        assert_eq!(
            said.lines()
                .filter(|l| l.starts_with("  markdown  "))
                .count(),
            1,
            "{said}"
        );
        assert!(
            !said.contains('✓') && !said.contains('✘'),
            "nothing was looked for: {said}"
        );
    }

    /// The clipboard names the first reader installed, or every one it
    /// looked for.
    #[test]
    fn the_clipboard_names_its_reader_or_what_it_looked_for() {
        let none = clipboard(&|_: &str, _: &str| None);
        assert!(none.contains("pbpaste, wl-paste, xclip, xsel"), "{none}");
        let some =
            clipboard(&|_: &str, c: &str| (c == "xclip").then(|| PathBuf::from("/usr/bin/xclip")));
        assert!(
            some.contains("xclip") && !some.contains("pbpaste"),
            "{some}"
        );
    }
}
