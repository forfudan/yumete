//! **A 碼表 comes in two forms**, compiled (`schemes/lingming.ytab`) and as
//! its source (`schemes/lingming.codes.txt`), and the installed Yume may name
//! one while the binary carries the other.
//!
//! A binary of its own: what is carried is set once per process.

use std::path::PathBuf;
use yume_core::CodeTable;
use yumete_ime::{Carried, ImeSession, Scheme, TableSource};

fn lingming_toml() -> String {
    let yume = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../yume");
    std::fs::read_to_string(yume.join("frontends/schemes/lingming.toml")).expect("yume's own file")
}

fn compiled(rows: &str) -> Vec<u8> {
    let mut table = CodeTable::new();
    table.load_text(rows);
    let at = std::env::temp_dir().join(format!("yumete-forms-{}.ytab", std::process::id()));
    table.write_binary(&at.to_string_lossy()).expect("write");
    let bytes = std::fs::read(&at).expect("read back");
    let _ = std::fs::remove_file(&at);
    bytes
}

fn file(name: &str) -> Option<Vec<u8>> {
    (name == "schemes/lingming.ytab").then(|| compiled("a 啊\n"))
}

fn first(ime: &mut ImeSession, key: char) -> String {
    ime.input(key);
    ime.top_candidate().to_string()
}

#[test]
fn a_carried_table_answers_for_the_form_the_installed_scheme_names() {
    let toml = lingming_toml();
    assert!(
        toml.contains("codes = \"schemes/lingming.codes.txt\""),
        "the scheme file names the source form"
    );
    let dir = std::env::temp_dir().join(format!("yumete-forms-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("schemes")).expect("mkdir");
    std::fs::write(dir.join("schemes/lingming.toml"), toml).expect("write");
    yumete_ime::carry(Carried {
        file,
        has: |name| file(name).is_some(),
        names: || vec!["schemes/lingming.ytab"],
        version: None,
    });
    let dirs = vec![dir.clone()];
    yumete_ime::discover(&dirs);

    // Nothing but the scheme file is installed.
    let mut ime = ImeSession::new(Scheme::LINGMING, dirs.clone());
    assert!(ime.available());
    assert_eq!(first(&mut ime, 'a'), "啊");
    assert!(matches!(ime.table_source(), Some(TableSource::Builtin(_))));

    // A source that cannot be built from: its other files are not there.
    std::fs::write(dir.join("schemes/lingming.codes.txt"), "a\t吖\n").expect("write");
    let mut ime = ImeSession::new(Scheme::LINGMING, dirs);
    assert!(ime.available());
    assert_eq!(first(&mut ime, 'a'), "啊");

    let mut ime = ImeSession::builtin(Scheme::LINGMING).expect("carried in the other form");
    assert_eq!(first(&mut ime, 'a'), "啊");
    let _ = std::fs::remove_dir_all(&dir);
}
