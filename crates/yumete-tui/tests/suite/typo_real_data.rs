//! **`:check-typo` against 宇浩's real tables** (#1070).
//!
//! The thresholds in `yumete_core::typo` are set against the real 詞頻表, so
//! this is where they are held to it: a homophone slip in a 成語 is listed in
//! both scripts, and two spellings that are both words, 的/地/得 and 在/再 are
//! not. Skipped, with a note, when the tables are not installed in the user
//! data directory (`scripts/build.sh` installs them).

use std::path::PathBuf;

use yumete_core::editor::Editor;
use yumete_core::TextStore;
use yumete_ime::{ImeSession, Scheme};

fn data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    let dir = base.join("yumete");
    (dir.join("schemes/lingming.ytab").is_file()
        || dir.join("schemes/lingming.codes.txt").is_file())
    .then_some(dir)
}

/// The listing `:check-typo` writes for `text`, one row per line.
fn listed(session: &ImeSession, name: &str, text: &str) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("yumete-typo-real-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.md"));
    std::fs::write(&path, text).unwrap();
    let mut ed = Editor::new();
    ed.set_root(&dir);
    ed.open_file(&path).unwrap();
    ed.set_segmenter(Box::new(session.segmenter()));
    ed.set_reader(Box::new(session.reader()));
    ed.execute(":check-typo").unwrap();
    let rows = match ed.current_buffer().display_name() == format!("{name}.md") {
        true => Vec::new(),
        false => ed
            .current_buffer()
            .text()
            .lines()
            .map(str::to_string)
            .collect(),
    };
    std::fs::remove_dir_all(&dir).ok();
    rows
}

#[test]
fn check_typo_finds_idiom_slips_and_leaves_words_alone() {
    let Some(dir) = data_dir() else {
        eprintln!("skipping: no installed IME data (run scripts/build.sh)");
        return;
    };
    let session = ImeSession::new(Scheme::LINGMING, vec![dir]);
    if !session.segmenter().is_available() {
        eprintln!("skipping: the language tables are not installed");
        return;
    }
    let traditional = listed(
        &session,
        "tc",
        "大家再接再勵，繼續努力。\n孩子們迫不急待地打開禮物。\n他們爭的是權利，不是權力。\n\
         他高興地跑，跑得很快，是個快樂的人。\n我們再試一次，他在家裏等。\n做事要按步就班，不能急。\n",
    );
    let want = |row: &str, at: &str, written: &str, wanted: &str| {
        row.starts_with(&format!("{at}: ")) && row.contains(written) && row.contains(wanted)
    };
    assert_eq!(traditional.len(), 3, "{traditional:#?}");
    assert!(
        want(&traditional[0], "1", "再接再勵", "再接再厲"),
        "{traditional:#?}"
    );
    assert!(
        want(&traditional[1], "2", "迫不急待", "迫不及待"),
        "{traditional:#?}"
    );
    assert!(
        want(&traditional[2], "6", "按步就班", "按部就班"),
        "{traditional:#?}"
    );

    let simplified = listed(
        &session,
        "sc",
        "大家再接再励，继续努力。\n他们争的是权利，不是权力。\n他一股作气跑到了山顶。\n\
         他高兴地跑，跑得很快，是个快乐的人。\n她每次考试都名列前矛。\n",
    );
    assert_eq!(simplified.len(), 3, "{simplified:#?}");
    assert!(
        want(&simplified[0], "1", "再接再励", "再接再厉"),
        "{simplified:#?}"
    );
    assert!(
        want(&simplified[1], "3", "一股作气", "一鼓作气"),
        "{simplified:#?}"
    );
    assert!(
        want(&simplified[2], "5", "名列前矛", "名列前茅"),
        "{simplified:#?}"
    );
}
