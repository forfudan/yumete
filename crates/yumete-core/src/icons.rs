//! **What a file's type looks like before its name** (#1040): a
//! two-letter tag for `[editor] icons = "ascii"`, a glyph for `"nerd"`.
//!
//! One table, [`TYPES`]. Each row is one type of file: its tag, its glyph,
//! and the names that are it — whole file names, extensions, and the
//! [`Language`]s whose extensions [`Language::from_extension`] already
//! knows, so a language's list of extensions is written once, there.
//!
//! **Every glyph is Nerd Fonts' Material Design set** (`nf-md-*`,
//! U+F0001 and up, plane 15), named in the comment beside it because a code
//! point alone cannot be reviewed (Nerd Fonts v3.x names). Never one of the
//! BMP private use area's: Yuniversus keeps its 字根 there, more than a
//! hundred of them inside Nerd's Octicons block (U+F400–U+F532), so an
//! octicon such as the usual `.md` icon would be drawn as a 字根 by any
//! terminal that lists Yuniversus first. Yuniversus has nothing in plane
//! 15, and a test holds the table to it.
//!
//! Warning: **only drawn, never matched or written.** A picker's highlights
//! are indices into its label, so the icon is a column of its own and never
//! part of a label or a name.

use crate::code::Language;

/// One type of file.
#[derive(Debug)]
pub struct FileType {
    /// Two ASCII cells, upper case: `MD`, `TY`, `RS`. A one-letter
    /// language keeps its letter and a blank (`C `, `R `); C++ and C#
    /// keep their own sign (`C+`, `C#`).
    pub tag: &'static str,
    /// A Nerd Fonts Material Design glyph, two cells wide here as every
    /// private-use character is (`yumete_cjk::char_width`).
    pub glyph: char,
    /// Whole file names as projects spell them, compared without case,
    /// between spaces. A name ending in `*` also takes what a project writes after
    /// it: `README.md`, `LICENSE-MIT` (see [`stem_matches`]).
    names: &'static str,
    /// Extensions, lower case and compared without case, between spaces.
    extensions: &'static str,
    /// The languages whose extensions are this type.
    languages: &'static [Language],
}

/// A folder, closed (`nf-md-folder`).
pub const FOLDER: char = '\u{f024b}';
/// A folder showing what is in it (`nf-md-folder_open`).
pub const FOLDER_OPEN: char = '\u{f0770}';
/// A file of no type in [`TYPES`] (`nf-md-file_outline`).
pub const FILE: char = '\u{f0224}';

const fn row(
    tag: &'static str,
    glyph: char,
    names: &'static str,
    extensions: &'static str,
    languages: &'static [Language],
) -> FileType {
    FileType {
        tag,
        glyph,
        names,
        extensions,
        languages,
    }
}

/// Every type of file with a tag and a glyph: prose first, then data and
/// configuration, code, media, and the files a project names for itself.
pub static TYPES: &[FileType] = &[
    // Prose.
    row("MD", '\u{f0354}', "", "md markdown mdx mkd mdown rmd qmd", &[]), // nf-md-language_markdown
    row("TY", '\u{f0b1b}', "", "typ", &[Language::Typst]), // nf-md-alpha_t_box
    row("TX", '\u{f09ee}', "", "txt text", &[]), // nf-md-file_document_outline
    row("OR", '\u{f15c2}', "", "org", &[]), // nf-md-unicorn
    row("TE", '\u{f0fc9}', "", "tex latex ltx sty cls dtx", &[]), // nf-md-math_integral_box
    row("BI", '\u{f125f}', "", "bib", &[]), // nf-md-bookshelf
    row("RT", '\u{f0284}', "", "rst", &[]), // nf-md-format_text
    row("AD", '\u{f0b08}', "", "adoc asciidoc", &[]), // nf-md-alpha_a_box
    row("WD", '\u{f022c}', "", "doc docx docm odt rtf pages", &[]), // nf-md-file_word
    row("PD", '\u{f0226}', "", "pdf", &[]), // nf-md-file_pdf_box
    row("EP", '\u{f05da}', "", "epub mobi azw3", &[]), // nf-md-book_open_page_variant
    row("SU", '\u{f0a17}', "", "srt vtt ass", &[]), // nf-md-subtitles_outline
    row("LG", '\u{f09ed}', "", "log", &[]), // nf-md-text_box_outline
    row("DF", '\u{f08aa}', "", "diff patch", &[]), // nf-md-file_compare
    // Data and configuration.
    row("TO", '\u{f107b}', "", "", &[Language::Toml]), // nf-md-file_cog
    row("JN", '\u{f0626}', "", "", &[Language::Json]), // nf-md-code_json
    row("YM", '\u{f0b20}', "", "", &[Language::Yaml]), // nf-md-alpha_y_box
    row("CV", '\u{f0218}', "", "csv", &[]), // nf-md-file_delimited
    row("TV", '\u{f0c7e}', "", "tsv", &[]), // nf-md-file_table
    row("XM", '\u{f05c0}', "", "xml xsd xsl xslt plist", &[]), // nf-md-xml
    row("CF", '\u{f0493}', ".editorconfig", "ini cfg conf config properties", &[]), // nf-md-cog
    row(
        "EV",
        '\u{f030b}', // nf-md-key_variant
        ".env .envrc .env.local .env.example .env.development .env.production .env.test",
        "env",
        &[],
    ),
    row("SQ", '\u{f01bc}', "", "sql", &[]), // nf-md-database
    row("DB", '\u{f01bc}', "", "db sqlite sqlite3", &[]), // nf-md-database
    row("LK", '\u{f033e}', "", "lock", &[]), // nf-md-lock
    row("NB", '\u{f082e}', "", "ipynb", &[]), // nf-md-notebook
    // Code.
    row("C ", '\u{f0671}', "", "", &[Language::C]), // nf-md-language_c
    row("C+", '\u{f0672}', "", "", &[Language::Cpp]), // nf-md-language_cpp
    row("C#", '\u{f031b}', "", "cs csx", &[]), // nf-md-language_csharp
    row("AA", '\u{f1077}', "", "", &[Language::Ada]), // nf-md-face_woman
    row("SH", '\u{f1183}', "", "fish", &[Language::Bash]), // nf-md-bash
    row("AS", '\u{f035b}', "", "", &[Language::Gas, Language::Nasm]), // nf-md-memory
    row("CS", '\u{f031c}', "", "", &[Language::Css]), // nf-md-language_css3
    row("SA", '\u{f07ec}', "", "scss sass less", &[]), // nf-md-sass
    row("GO", '\u{f07d3}', "go.mod go.sum go.work", "", &[Language::Go]), // nf-md-language_go
    row("HT", '\u{f031d}', "", "", &[Language::Html]), // nf-md-language_html5
    row("JV", '\u{f0b37}', "", "", &[Language::Java]), // nf-md-language_java
    row("JS", '\u{f031e}', "", "", &[Language::JavaScript]), // nf-md-language_javascript
    row("TS", '\u{f06e6}', "", "", &[Language::TypeScript, Language::Tsx]), // nf-md-language_typescript
    row("LU", '\u{f08b1}', "", "", &[Language::Lua]), // nf-md-language_lua
    row("MO", '\u{f0238}', "", "", &[Language::Mojo]), // nf-md-fire
    row("PA", '\u{f0b17}', "", "", &[Language::Pascal]), // nf-md-alpha_p_box
    row("PY", '\u{f0320}', "pyproject.toml requirements.txt", "pyi", &[Language::Python]), // nf-md-language_python
    row("R ", '\u{f07d4}', "", "", &[Language::R]), // nf-md-language_r
    row("RS", '\u{f1617}', "", "", &[Language::Rust]), // nf-md-language_rust
    row("ZG", '\u{f0b21}', "", "", &[Language::Zig]), // nf-md-alpha_z_box
    row("RB", '\u{f0d2d}', "Gemfile Gemfile.lock Rakefile", "rb gemspec rake erb", &[]), // nf-md-language_ruby
    row("PH", '\u{f031f}', "", "php", &[]), // nf-md-language_php
    row("SW", '\u{f06e5}', "", "swift", &[]), // nf-md-language_swift
    row("KT", '\u{f1219}', "", "kt kts", &[]), // nf-md-language_kotlin
    row("HS", '\u{f0c92}', "", "hs lhs cabal", &[]), // nf-md-language_haskell
    row("FO", '\u{f121a}', "", "f f90 f95 f03 f08 for", &[]), // nf-md-language_fortran
    row("LS", '\u{f0627}', "", "lisp el scm ss rkt clj cljs cljc edn fnl", &[]), // nf-md-lambda
    row("NX", '\u{f1105}', "", "nix", &[]), // nf-md-nix
    row("VU", '\u{f0844}', "", "vue", &[]), // nf-md-vuejs
    row("GQ", '\u{f0877}', "", "graphql gql", &[]), // nf-md-graphql
    row("PS", '\u{f0a0a}', "", "ps1 psm1 psd1", &[]), // nf-md-powershell
    row("BT", '\u{f018d}', "", "bat cmd", &[]), // nf-md-console
    row("TF", '\u{f1062}', "", "tf tfvars hcl", &[]), // nf-md-terraform
    // Pictures, sound, film, archives, fonts, office files.
    row("SV", '\u{f0721}', "", "svg", &[]), // nf-md-svg
    row(
        "IM",
        '\u{f021f}', // nf-md-file_image
        "",
        "png jpg jpeg gif webp bmp tif tiff ico heic heif avif psd",
        &[],
    ),
    row(
        "AU",
        '\u{f0223}', // nf-md-file_music
        "",
        "mp3 wav flac ogg oga opus m4a aac aiff mid midi",
        &[],
    ),
    row("VI", '\u{f022b}', "", "mp4 m4v mov mkv webm avi wmv flv", &[]), // nf-md-file_video
    row("ZP", '\u{f05c4}', "", "zip tar gz tgz bz2 xz zst 7z rar", &[]), // nf-md-zip_box
    row("FT", '\u{f06d6}', "", "ttf otf ttc woff woff2", &[]), // nf-md-format_font
    row("XL", '\u{f021b}', "", "xlsx xls xlsm ods numbers", &[]), // nf-md-file_excel
    row("PP", '\u{f0227}', "", "pptx ppt odp key", &[]), // nf-md-file_powerpoint
    // Files a project names for itself.
    row("CG", '\u{f03d7}', "Cargo.toml Cargo.lock", "", &[]), // nf-md-package_variant_closed
    row("NP", '\u{f06f7}', "package.json package-lock.json .npmrc", "", &[]), // nf-md-npm
    row(
        "DK",
        '\u{f0868}', // nf-md-docker
        "Dockerfile Containerfile .dockerignore docker-compose.yml docker-compose.yaml compose.yml compose.yaml",
        "dockerfile",
        &[],
    ),
    row("MK", '\u{f1064}', "Makefile GNUmakefile justfile", "mk mak just", &[]), // nf-md-tools
    row("CM", '\u{f1323}', "CMakeLists.txt", "cmake", &[]), // nf-md-hammer_wrench
    row(
        "GT",
        '\u{f02a2}', // nf-md-git
        ".gitignore .gitattributes .gitmodules .gitkeep .gitconfig .mailmap",
        "",
        &[],
    ),
    row("RE", '\u{f02fd}', "README*", "", &[]), // nf-md-information_outline
    row("LI", '\u{f05d1}', "LICENSE* LICENCE* COPYING* UNLICENSE", "", &[]), // nf-md-scale_balance
    row("CH", '\u{f027b}', "CHANGELOG* CHANGES*", "", &[]), // nf-md-format_list_numbered
];

/// **What a project writes after `README`, `LICENSE`, `CHANGELOG`** and
/// still means that file: nothing, a prose extension, or a dash or an
/// underscore and a variant (`LICENSE-MIT`, `README_zh.md`). Not any
/// extension at all — `readme.rs` is Rust.
fn stem_matches(stem: &str, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(stem) else {
        return false;
    };
    rest.is_empty()
        || rest.starts_with(['-', '_'])
        || matches!(
            rest,
            ".md" | ".markdown" | ".txt" | ".text" | ".rst" | ".org" | ".typ" | ".adoc"
        )
}

/// **The type of the file called `name`** — its last path component; a
/// path is cut to that. A whole name is asked first (`Cargo.toml` before
/// `.toml`), then the extension, then the language that extension is.
/// `None` for a type not in [`TYPES`].
pub fn of(name: &str) -> Option<&'static FileType> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    if name.is_empty() {
        return None;
    }
    let lower = name.to_lowercase();
    let whole = TYPES.iter().find(|t| {
        t.names.split(' ').any(|n| match n.strip_suffix('*') {
            Some(stem) => stem_matches(&stem.to_lowercase(), &lower),
            None => n.eq_ignore_ascii_case(&lower),
        })
    });
    if whole.is_some() {
        return whole;
    }
    // The text after the last dot, even in a name that starts with it:
    // `.zshrc` is a shell script.
    let (_, extension) = name.rsplit_once('.')?;
    if extension.is_empty() {
        return None;
    }
    let lowered = extension.to_lowercase();
    if let Some(t) = TYPES
        .iter()
        .find(|t| t.extensions.split(' ').any(|e| e == lowered))
    {
        return Some(t);
    }
    let language = Language::from_extension(extension)?;
    TYPES.iter().find(|t| t.languages.contains(&language))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str) -> Option<&'static str> {
        of(name).map(|t| t.tag)
    }

    /// **Every glyph is in plane 15's private use area**, where Nerd Fonts
    /// keeps its Material Design set and Yuniversus keeps nothing. A glyph
    /// copied from Octicons, Seti or devicons (all in the BMP's private use
    /// area, which Yuniversus fills with 字根) fails here.
    #[test]
    fn every_glyph_is_in_plane_fifteen() {
        let glyphs = TYPES
            .iter()
            .map(|t| t.glyph)
            .chain([FOLDER, FOLDER_OPEN, FILE]);
        for g in glyphs {
            assert!(
                (0xF_0000..=0xF_FFFD).contains(&(g as u32)),
                "U+{:04X} is outside U+F0000–U+FFFFD",
                g as u32
            );
            assert_eq!(
                yumete_cjk::str_width(&g.to_string()),
                2,
                "U+{:04X}",
                g as u32
            );
        }
    }

    #[test]
    fn every_tag_is_two_ascii_cells_and_its_own() {
        let mut seen = std::collections::HashSet::new();
        for t in TYPES {
            let b = t.tag.as_bytes();
            assert_eq!(b.len(), 2, "{:?}", t.tag);
            assert!(b[0].is_ascii_uppercase(), "{:?}", t.tag);
            assert!(
                b[1].is_ascii_uppercase() || b[1].is_ascii_digit() || b" +#".contains(&b[1]),
                "{:?}",
                t.tag
            );
            assert!(seen.insert(t.tag), "{:?} twice", t.tag);
        }
    }

    #[test]
    fn no_name_or_extension_is_in_two_rows() {
        let mut names = std::collections::HashSet::new();
        let mut extensions = std::collections::HashSet::new();
        let mut languages = Vec::new();
        for t in TYPES {
            for n in t.names.split(' ').filter(|n| !n.is_empty()) {
                assert!(names.insert(n.to_lowercase()), "{n} twice");
            }
            for e in t.extensions.split(' ').filter(|e| !e.is_empty()) {
                assert_eq!(e, e.to_lowercase(), "extensions are written lower case");
                assert!(extensions.insert(e), "{e} twice");
            }
            for l in t.languages {
                assert!(!languages.contains(l), "{l:?} twice");
                languages.push(*l);
            }
        }
    }

    /// A language yumete colours is a type here too.
    #[test]
    fn every_language_has_a_row() {
        for l in Language::ALL {
            assert!(TYPES.iter().any(|t| t.languages.contains(&l)), "{l:?}");
        }
    }

    #[test]
    fn a_file_is_known_by_its_name_then_its_extension() {
        assert_eq!(tag("草稿.md"), Some("MD"));
        assert_eq!(tag("章节.typ"), Some("TY"));
        assert_eq!(tag("notes.TXT"), Some("TX"));
        assert_eq!(tag("src/main.rs"), Some("RS"));
        assert_eq!(
            tag("widget.hpp"),
            Some("C+"),
            "through Language::from_extension"
        );
        assert_eq!(tag("view.tsx"), Some("TS"));
        assert_eq!(tag(".zshrc"), Some("SH"));
        assert_eq!(
            tag("Cargo.toml"),
            Some("CG"),
            "the whole name before the extension"
        );
        assert_eq!(tag("other.toml"), Some("TO"));
        assert_eq!(tag("Makefile"), Some("MK"));
        assert_eq!(tag(".gitignore"), Some("GT"));
        assert_eq!(tag("README"), Some("RE"));
        assert_eq!(tag("README.md"), Some("RE"));
        assert_eq!(tag("readme_zh.md"), Some("RE"));
        assert_eq!(tag("LICENSE-MIT"), Some("LI"));
        assert_eq!(
            tag("readme.rs"),
            Some("RS"),
            "a stem takes prose, not any extension"
        );
        assert_eq!(tag(".env.local"), Some("EV"));
        assert_eq!(tag("archive.tar.gz"), Some("ZP"));
        assert_eq!(tag("unknown.qqq"), None);
        assert_eq!(tag("plain"), None);
        assert_eq!(tag("trailing."), None);
        assert_eq!(tag(""), None);
    }
}
