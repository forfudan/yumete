//! What `[^`, `](#`, `[[` and `[[page#` can be finished with (#418 二、三).
//!
//! Two references a manuscript keeps needing and neither of which the hand can
//! remember: the tag of a footnote written four hundred lines down, and the
//! anchor of a chapter whose title is 「第十七章　雨夜」. Both answers are
//! already in the file; the editor was making the writer scroll for them.
//!
//! **Nothing is written until Tab.** The panel opens by itself, because a
//! completion nobody knows about is not one, but the buffer is not touched
//! until the writer asks — so a reference typed out in full never has an
//! editor's guess in it. From there on it is the panel word completion uses,
//! with its keys (`completion.rs`): each `Tab` writes the next reference in,
//! closing brackets and all, `Enter` keeps it, `C-c` takes it back out.

use super::*;

/// How many references the panel offers at once.
///
/// A manuscript with two hundred notes in it would otherwise open a panel
/// taller than the page, and nobody reads past the first screen of a list they
/// are narrowing by typing anyway.
const MOST: usize = 24;

/// **A path as a wiki link spells it: `/`, on every platform**.
///
/// Warning: **this one goes into the manuscript.** Windows spells its own paths
/// with a backslash, and a link typed there would not resolve on the machine
/// the next chapter is written on — while `/` resolves on both, because Windows
/// takes it too. So the link is normalised, and the folder named beside it in
/// the panel says the same thing.
///
/// Only the Windows spelling is rewritten: a backslash is a legal character in
/// a unix filename, and a file really called `a\b.md` keeps its name.
fn as_a_link_spells_it(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    match cfg!(windows) {
        true => text.replace('\\', "/"),
        false => text.into_owned(),
    }
}

/// How far back from the caret a trigger may be.
const LOOK_BACK: usize = 96;

/// Which reference is being finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refers {
    /// `[^` — a footnote tag.
    Note,
    /// `](#` — a heading in this file.
    Anchor,
    /// `[[` — another file near this one (#418 三).
    File,
    /// `[[page#` — a heading in the file `page` names.
    Section,
    /// `[@` — a citation key, Pandoc's syntax in Markdown.
    Cite,
    /// `@` in Typst — a citation key, or a label the document sets.
    Label,
}

impl Refers {
    /// The bracket a finished reference ends with, and how many of it.
    fn closer(self) -> (char, usize) {
        match self {
            Refers::Note => (']', 1),
            Refers::Anchor => (')', 1),
            Refers::File | Refers::Section => (']', 2),
            Refers::Cite => (']', 1),
            // Typst's `@key` is closed by whatever follows it.
            Refers::Label => (']', 0),
        }
    }
}

/// One thing the trigger can be finished with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// What gets written in place of what has been typed, closing bracket and
    /// all.
    pub text: String,
    /// What the panel shows: the same without the bracket it closes, since
    /// `舊註]` reads as a typo in a list of tags.
    pub label: String,
    /// What it is, in the quiet ink beside it: a note's first words, the
    /// folder a page is in, a heading's level and the heading it is under.
    pub note: Option<String>,
}

impl Candidate {
    fn new(label: String, close: &str, note: Option<String>) -> Self {
        Candidate {
            text: format!("{label}{close}"),
            label,
            note,
        }
    }
}

/// A trigger standing open at the cursor, and what it offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub refers: Refers,
    /// Where the typed part starts — the range a pick replaces is `at..cursor`.
    pub at: usize,
    /// What has been typed since the trigger.
    pub typed: String,
    pub choices: Vec<Candidate>,
}

/// The pick Tab is walking, kept because the typed text is replaced by each
/// candidate in turn and so can no longer say what was being completed.
#[derive(Debug, Clone)]
pub(super) struct Walking {
    pub(super) refers: Refers,
    pub(super) at: usize,
    /// What the writer typed, restored to the recording when a pick replaces
    /// an earlier pick.
    pub(super) typed: String,
    /// What the last Tab wrote, so the next one replaces it and not the
    /// writer's own text.
    pub(super) wrote: Option<String>,
    pub(super) choices: Vec<Candidate>,
    pub(super) index: usize,
    /// Closers that were already there, which the caret stepped past after
    /// the pick (auto-pairs wrote them).
    pub(super) past: usize,
}

impl Editor {
    /// The reference standing open at the cursor, if one is.
    ///
    /// Recomputed rather than remembered: it is a scan back over a handful of
    /// characters, and only when those characters spell a trigger does it read
    /// the file. Remembering it would mean invalidating it on every edit,
    /// which is the same cost paid at a worse moment.
    pub fn reference_offer(&self) -> Option<Offer> {
        if self.mode != Mode::Insert {
            return None;
        }
        let typst = match self.syntax() {
            crate::syntax::Syntax::Markdown => false,
            crate::syntax::Syntax::Typst => true,
            _ => return None,
        };
        // A grid's cell is one field wide and Tab already means「next cell」in
        // it; a footnote inside a table is not worth taking that key away.
        if self.table_here() {
            return None;
        }
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let start = rope.line_to_char(line);
        // **A bounded look back.** Neither a tag nor an anchor is long, and a
        // novel's paragraph is one line of some thousands of characters that
        // this would otherwise copy on every frame while the caret sits after
        // a `[`.
        let from = start.max(self.sel.head().saturating_sub(LOOK_BACK));
        let before: Vec<char> = rope.slice(from..self.sel.head()).chars().collect();
        let (refers, typed) = match typst {
            true => typst_trigger(&before)?,
            false => trigger(&before)?,
        };
        // `[[雨夜#雪` is finished from 雪 on; the page is what it is read in.
        let (page, typed) = match refers {
            Refers::Section => match typed.split_once('#') {
                Some((page, part)) => (page.to_string(), part.to_string()),
                None => return None,
            },
            _ => (String::new(), typed),
        };
        // A `[^` quoted in a fence is four characters of somebody's example.
        //
        // Warning: **Asked after the trigger**, for the reason [`Self::continue_the_list`]
        // asks it last: `block_of` walks from the top of the file and its cache
        // is keyed on the revision, so a walk per keystroke is a walk per
        // keystroke. Down here it is paid for only while a reference stands
        // open at the caret. `:render off` reports every line as prose and so
        // has the same blind spot there as it has for lists.
        if self.block_of(line).is_literal() {
            return None;
        }
        let at = self.sel.head() - typed.chars().count();
        let choices = match refers {
            Refers::Note => self.note_choices(&typed),
            Refers::Anchor => self.anchor_choices(&typed),
            Refers::File => self.file_choices(&typed),
            Refers::Section => self.section_choices(&page, &typed),
            Refers::Cite => self.cite_choices(&typed, false),
            Refers::Label => self.cite_choices(&typed, true),
        };
        match choices.is_empty() {
            true => None,
            false => Some(Offer {
                refers,
                at,
                typed,
                choices,
            }),
        }
    }

    /// Every footnote tag this file already uses, and — when nothing narrows
    /// it away — the next free number.
    ///
    /// The next free number is the one candidate that is *not* in the file,
    /// and it is the common case: `[^` is usually the start of a new note.
    /// It comes last all the same, because a tag already written is a tag with
    /// a note under it, and picking the wrong one of those silently points a
    /// sentence at somebody else's footnote.
    fn note_choices(&self, typed: &str) -> Vec<Candidate> {
        let rope = self.current_buffer().rope();
        let mut tags: Vec<String> = Vec::new();
        let mut bodies: std::collections::HashMap<String, String> = Default::default();
        let mut taken: std::collections::BTreeSet<usize> = Default::default();
        // **One walk, line by line.** Reading the file into a `String` and
        // asking [`Editor::footnote_body`] per tag is a whole-file scan for
        // every candidate, and this runs while somebody is typing.
        for line in 0..rope.len_lines() {
            let text = rope.line(line).to_string();
            for tag in crate::markdown::footnote_tags(&text) {
                if !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
            taken.extend(crate::markdown::footnote_numbers(&text));
            // `[^甲]: …` at the head of a line is where that note is written.
            if let Some((tag, body)) = text
                .trim_start()
                .strip_prefix("[^")
                .and_then(|rest| rest.split_once("]:"))
            {
                bodies.insert(tag.to_string(), body.trim().to_string());
            }
        }
        let close = self.closes_with(']');
        let mut out: Vec<Candidate> = tags
            .iter()
            .filter(|tag| tag.starts_with(typed))
            .take(MOST)
            .map(|tag| {
                Candidate::new(
                    tag.clone(),
                    &close,
                    bodies.get(tag).map(|body| first_words(body)),
                )
            })
            .collect();
        let fresh = (1..).find(|n| !taken.contains(n)).unwrap_or(1).to_string();
        if fresh.starts_with(typed) {
            out.push(Candidate::new(
                fresh,
                &close,
                Some(say!("complete.a-new-one")),
            ));
        }
        out
    }

    /// This file's headings, as the anchor a Markdown reader would give them.
    fn anchor_choices(&self, typed: &str) -> Vec<Candidate> {
        let close = self.closes_with(')');
        let headings: Vec<(usize, String)> = self
            .outline()
            .into_iter()
            .map(|(_, level, title)| (level, title))
            .collect();
        let notes = heading_notes(&headings);
        headings
            .into_iter()
            .zip(notes)
            .map(|((_, title), note)| (crate::markdown::anchor(&title), note))
            .filter(|(slug, _)| !slug.is_empty() && slug.starts_with(typed))
            .take(MOST)
            .map(|(slug, note)| Candidate::new(slug, &close, Some(note)))
            .collect()
    }

    /// **The headings of the page `[[page#` names**, written as `gd` reads
    /// them: the heading's own words, which is also what Obsidian writes.
    ///
    /// The page is the file `gd` would open — this folder first, then the
    /// project's nearest — and an empty one is this file, as `[[#雪]]` is.
    /// No file, no panel: a heading list for a page that is not there would
    /// be a guess.
    ///
    /// Warning: **One row per heading `gd` can reach.** `gd` goes to the first
    /// heading whose words match, so a second 「雪」 further down is the same
    /// link; offering it twice would offer one place under two rows.
    fn section_choices(&self, page: &str, typed: &str) -> Vec<Candidate> {
        let close = self.closes_with_n(']', 2);
        let headings: Vec<(usize, String)> =
            match page.is_empty() {
                true => self
                    .outline()
                    .into_iter()
                    .map(|(_, level, title)| (level, title))
                    .collect(),
                false => {
                    let resolved = self.links.as_ref().zip(self.current_file_path()).and_then(
                        |(index, from)| index.resolve(page, &from).map(Path::to_path_buf),
                    );
                    let Some(file) = self
                        .wiki_page_tries(page, resolved)
                        .into_iter()
                        .find(|p| p.is_file())
                    else {
                        return Vec::new();
                    };
                    self.headings_of_page(&file)
                }
            };
        let want = typed.to_lowercase();
        let mut seen: std::collections::HashSet<String> = Default::default();
        let notes = heading_notes(&headings);
        headings
            .into_iter()
            .zip(notes)
            // A heading holding `]]` or `|` would end the link inside it.
            .filter(|((_, title), _)| !title.contains("]]") && !title.contains('|'))
            .filter(|((_, title), _)| seen.insert(heading_key(title)))
            .filter(|((_, title), _)| want.is_empty() || title.to_lowercase().contains(&want))
            .take(MOST)
            .map(|((_, title), note)| Candidate::new(title, &close, Some(note)))
            .collect()
    }

    /// The headings of another file, as [`Editor::outline`] would list them
    /// once `gd` had opened it: from the buffer holding it when one does,
    /// since that is the text `gd` shows, else from the disk.
    fn headings_of_page(&self, file: &Path) -> Vec<(usize, String)> {
        let held = self.buffer_holding(file).map(|i| &self.buffers[i]);
        let stamp: crate::editor::PageStamp = match held {
            Some(buffer) => (None, Some((buffer.id(), buffer.revision()))),
            None => (
                std::fs::metadata(file).and_then(|m| m.modified()).ok(),
                None,
            ),
        };
        if let Some((path, at, titles)) = self.page_headings.borrow().as_ref() {
            if path == file && *at == stamp {
                return titles.clone();
            }
        }
        let (rope, syntax) = match held {
            Some(buffer) => (buffer.rope().clone(), buffer.syntax()),
            None => {
                let Ok(text) = std::fs::read_to_string(file) else {
                    return Vec::new();
                };
                let rope = ropey::Rope::from_str(&text);
                let named = file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let syntax = crate::syntax::from_extension(&named)
                    .unwrap_or_else(|| crate::syntax::sniff_rope(&rope));
                (rope, syntax)
            }
        };
        let blocks = match self.markup_visible() && syntax == crate::syntax::Syntax::Markdown {
            true => markdown_blocks(&rope),
            false => Vec::new(),
        };
        let block_of = |line: usize| blocks.get(line).copied().unwrap_or_default();
        let titles: Vec<(usize, String)> = super::render::outline_of(&rope, syntax, &block_of)
            .into_iter()
            .map(|(_, level, title)| (level, title))
            .collect();
        *self.page_headings.borrow_mut() = Some((file.to_path_buf(), stamp, titles.clone()));
        titles
    }

    /// **Every file near this one** — `[[`, Feature #418 三.
    ///
    /// Warning: **The folder this file is in, and what is under it — not the
    /// project.** A book's manuscript, its notes, its old drafts and its
    /// exports live under one tree, and rooting this at the book would tip
    /// several hundred unrelated names into a panel whose whole job is 「the
    /// few near here」. That is deliberately **not** where `:search-project` looks:
    /// 「find a word anywhere in the book」 and 「point at this stack on my
    /// desk」 are different questions (#419, `[^361]`).
    fn file_choices(&self, typed: &str) -> Vec<Candidate> {
        // **The whole project, nearest first** (not only #419's 「near here」):
        // what `[[` offers is what `gd` can follow, and `gd` looks across the
        // project. Nearness keeps 「this stack on my desk」 at the top of the
        // list; the rest is below it. Until the index has been read once, the
        // walk of this folder answers.
        let Some(index) = self.links.as_ref() else {
            return self.file_choices_nearby(typed);
        };
        let close = self.closes_with_n(']', 2);
        let Some(mine) = self.current_file_path() else {
            return Vec::new();
        };
        let here: Vec<std::path::Component> = mine
            .parent()
            .map(|p| p.components().collect())
            .unwrap_or_default();
        let real = std::fs::canonicalize(&mine).ok();
        let want = typed.to_lowercase();
        let mut found: Vec<(usize, String, Option<String>)> = Vec::new();
        for (i, path) in index.files.iter().enumerate() {
            if *path == mine || (real.is_some() && std::fs::canonicalize(path).ok() == real) {
                continue;
            }
            let shown = index.spelling(i);
            let name = path
                .file_stem()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !(want.is_empty() || shown.to_lowercase().contains(&want) || name.contains(&want)) {
                continue;
            }
            let shared = path
                .components()
                .zip(here.iter())
                .take_while(|(a, b)| a == *b)
                .count();
            let under = path
                .strip_prefix(&index.root)
                .ok()
                .and_then(|rel| rel.parent().map(as_a_link_spells_it))
                .filter(|d| !d.is_empty());
            found.push((shared, shown, under));
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        found
            .into_iter()
            .take(MOST)
            .map(|(_, shown, under)| {
                // The folder as a path is written, `卷一/`; a page at the
                // project's top is said to be there in a word.
                let folder = match under {
                    Some(dir) => format!("{dir}/"),
                    None => say!("complete.project-root"),
                };
                Candidate::new(shown, &close, Some(folder))
            })
            .collect()
    }

    /// The folder this file is in and what is under it — what `[[` offers
    /// until the project index is read.
    fn file_choices_nearby(&self, typed: &str) -> Vec<Candidate> {
        let close = self.closes_with_n(']', 2);
        // 同 `here_folder`：相對的緩衝區路徑按工作路徑算。
        let here = self.working_dir();
        let Some(root) = self
            .current_buffer()
            .path()
            .map(|p| here.join(p))
            .and_then(|p| p.parent().map(Path::to_path_buf))
        else {
            // A buffer with no file of its own has no 「near here」.
            return Vec::new();
        };
        let mine = self
            .current_buffer()
            .path()
            .and_then(|p| std::fs::canonicalize(p).ok());
        let mut found: Vec<(String, Option<String>)> = Vec::new();
        crate::editor::walk(&root, &mut |path| {
            if found.len() >= MOST * 4 {
                return;
            }
            // Not this file: a reference to the page you are writing on is
            // never what `[[` is for.
            if std::fs::canonicalize(path).ok() == mine {
                return;
            }
            let Ok(rel) = path.strip_prefix(&root) else {
                return;
            };
            // Warning: **A page, not a file.** `[[第三章]]` names a page and the
            // suffix is the manuscript's — `follow` puts this file's own on
            // first and `.md` second — so writing `[[卷二/雨夜.md]]` would
            // hand a reader back the thing the syntax exists to spare them.
            // The suffix comes off only when it is one this book uses.
            let suffix = self
                .current_buffer()
                .path()
                .and_then(|p| p.extension().map(|e| e.to_string_lossy().into_owned()));
            let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
            let page = match ext.as_deref() {
                Some(e) if Some(e) == suffix.as_deref() || e == "md" => rel.with_extension(""),
                _ => rel.to_path_buf(),
            };
            let shown = as_a_link_spells_it(&page);
            // **Matched on the whole path and on the name alone**, so `雨` finds
            // 「卷二/雨夜.md」 without anybody typing the folder first.
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let fits = typed.is_empty()
                || shown.to_lowercase().contains(&typed.to_lowercase())
                || name.to_lowercase().contains(&typed.to_lowercase());
            let under = page.parent().map(as_a_link_spells_it);
            if !fits {
                return;
            }
            // The folder beside the name, when there is one worth saying.
            found.push((shown, under.filter(|d| !d.is_empty())));
        });
        found
            .into_iter()
            .take(MOST)
            // Until the project is read, the folder is this file's: a page
            // beside it is `./`.
            .map(|(shown, under)| {
                Candidate::new(
                    shown,
                    &close,
                    Some(format!("{}/", under.as_deref().unwrap_or("."))),
                )
            })
            .collect()
    }

    /// **The keys a citation can name**: the bibliography's,
    /// with each entry's title beside it, and in Typst the labels the
    /// document sets too. Matched from the start of the key, case aside.
    fn cite_choices(&self, typed: &str, typst: bool) -> Vec<Candidate> {
        let text = self.current_buffer().rope().to_string();
        let want = typed.to_lowercase();
        let close = match typst {
            true => String::new(),
            false => self.closes_with(']'),
        };
        let mut out: Vec<Candidate> = Vec::new();
        if typst {
            out.extend(
                crate::cite::typst_labels(&text)
                    .into_iter()
                    .filter(|label| label.to_lowercase().starts_with(&want))
                    .map(|label| Candidate::new(label, "", Some(say!("complete.label")))),
            );
        }
        for (key, title) in self.bibliography_entries(&text, typst) {
            if key.to_lowercase().starts_with(&want) && !out.iter().any(|c| c.label == key) {
                out.push(Candidate::new(
                    key,
                    &close,
                    (!title.is_empty()).then(|| first_words(&title)),
                ));
            }
        }
        out.truncate(MOST);
        out
    }

    /// Every entry of the bibliographies this document can cite: the files it
    /// names and the `.bib` files beside it, each read once per change on
    /// disk.
    fn bibliography_entries(&self, text: &str, typst: bool) -> Vec<(String, String)> {
        let here = self.working_dir();
        let Some(dir) = self
            .current_buffer()
            .path()
            .map(|p| here.join(p))
            .and_then(|p| p.parent().map(Path::to_path_buf))
        else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = crate::cite::named_bibliographies(text, typst)
            .into_iter()
            .map(|p| dir.join(p))
            .collect();
        if let Ok(listing) = std::fs::read_dir(&dir) {
            let mut beside: Vec<PathBuf> = listing
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bib")))
                .collect();
            beside.sort();
            for path in beside {
                if !files.contains(&path) {
                    files.push(path);
                }
            }
        }
        let mut cache = self.bib_cache.borrow_mut();
        let mut out: Vec<(String, String)> = Vec::new();
        for file in files {
            let Ok(stamp) = std::fs::metadata(&file).and_then(|m| m.modified()) else {
                continue;
            };
            let fresh = cache.get(&file).is_some_and(|(at, _)| *at == stamp);
            if !fresh {
                let Ok(body) = std::fs::read_to_string(&file) else {
                    continue;
                };
                let ext = file
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase());
                let entries = match ext.as_deref() {
                    Some("bib") => crate::cite::bibtex_entries(&body),
                    Some("yml" | "yaml") => crate::cite::hayagriva_entries(&body),
                    _ => Vec::new(),
                };
                cache.insert(file.clone(), (stamp, entries));
            }
            for (key, title) in cache.get(&file).map(|(_, e)| e.clone()).unwrap_or_default() {
                if !out.iter().any(|(k, _)| *k == key) {
                    out.push((key, title));
                }
            }
        }
        out
    }

    /// The bracket a pick has to close, or nothing when it is already there.
    ///
    /// `[^1]` typed backwards — the closing bracket first, then the tag — is
    /// how a hand that knows Markdown types it, and writing a second one turns
    /// the reference into `[^1]]`.
    fn closes_with(&self, bracket: char) -> String {
        self.closes_with_n(bracket, 1)
    }

    /// The same for a reference that wants `want` of them — `[[…]]` (#418 三).
    ///
    /// Warning: **Counted, not merely looked at.** Asking 「is the next character a
    /// `]`」 answers 「then write none」, and a hand that typed one bracket
    /// before going back for the name was left with `[[卷二/雨夜.md]`.
    fn closes_with_n(&self, bracket: char, want: usize) -> String {
        let rope = self.current_buffer().rope();
        let there = rope
            .chars_at(self.sel.head().min(rope.len_chars()))
            .take(want)
            .take_while(|c| *c == bracket)
            .count();
        bracket.to_string().repeat(want.saturating_sub(there))
    }

    /// Whether the panel is on the page — for the one row that only needs to
    /// know that, without paying for the list.
    ///
    /// **A walk in progress counts.** Once Tab has written `[^7]` the caret is
    /// past a closing bracket and no trigger stands open any more, but Tab is
    /// still live and still the key that changes the pick; a hint that
    /// vanished there would be telling the reader the opposite.
    pub fn reference_open(&self) -> bool {
        self.mode == Mode::Insert
            && (self.reference.is_some()
                || (!self.reference_dismissed() && self.reference_offer().is_some()))
    }

    /// Whether the panel was put away by hand here, and nothing has been
    /// typed or moved since (see `completion_dismissed`).
    pub(super) fn reference_dismissed(&self) -> bool {
        let buffer = self.current_buffer();
        self.completion_dismissed == Some((buffer.id(), buffer.revision(), self.sel.head()))
    }

    /// Put the panel away until the text or the caret moves on.
    pub(super) fn dismiss_reference(&mut self) {
        self.reference = None;
        let buffer = self.current_buffer();
        self.completion_dismissed = Some((buffer.id(), buffer.revision(), self.sel.head()));
    }

    /// **`C-c` / `C-e`**: the reference written in comes back out, what was
    /// typed stands again, and the panel closes. Insert mode stays.
    pub(super) fn cancel_reference(&mut self) {
        if let Some(walk) = self.reference.take() {
            let upto = self.sel.head().saturating_sub(walk.past).max(walk.at);
            let done = self
                .without_cell_guard(|e| e.current_buffer_mut().replace(walk.at..upto, &walk.typed));
            if self.applied(done) {
                if let Some(wrote) = &walk.wrote {
                    self.rerecord(wrote, &walk.typed);
                }
                self.sel.set_head(walk.at + walk.typed.chars().count());
                self.sel.set_anchor(self.sel.head());
                self.refresh_goal_column();
            }
        }
        self.dismiss_reference();
    }

    /// Step Tab through the references, writing each one into the buffer.
    ///
    /// Whether it answered the Tab: it did not when there is no trigger at the
    /// cursor, and then Tab is the tab character it has always been.
    pub(super) fn cycle_reference(&mut self, step: isize) -> bool {
        let walk = match self.reference.take() {
            Some(walk) => {
                let n = walk.choices.len() as isize;
                let index = ((walk.index as isize + step).rem_euclid(n)) as usize;
                Walking { index, ..walk }
            }
            None => {
                let Some(offer) = self.reference_offer() else {
                    return false;
                };
                let index = match step >= 0 {
                    true => 0,
                    false => offer.choices.len() - 1,
                };
                Walking {
                    past: 0,
                    refers: offer.refers,
                    at: offer.at,
                    typed: offer.typed,
                    wrote: None,
                    choices: offer.choices,
                    index,
                }
            }
        };
        let text = walk.choices[walk.index].text.clone();
        // What this pick replaces: the writer's own text the first time, the
        // previous pick every time after.
        let taking = walk.wrote.clone().unwrap_or_else(|| walk.typed.clone());
        let upto = self.sel.head().saturating_sub(walk.past).max(walk.at);
        let done =
            self.without_cell_guard(|e| e.current_buffer_mut().replace(walk.at..upto, &text));
        if !self.applied(done) {
            return false;
        }
        // Past the closers the pick left out because they were there already
        // (auto-pairs wrote them, or the hand did), so what is typed next goes
        // after the reference, not into it.
        let end = walk.at + text.chars().count();
        let (bracket, want) = walk.refers.closer();
        let written = text
            .chars()
            .rev()
            .take(want)
            .take_while(|&c| c == bracket)
            .count();
        let rope = self.current_buffer().rope();
        let past = rope
            .chars_at(end.min(rope.len_chars()))
            .take(want - written)
            .take_while(|&c| c == bracket)
            .count();
        self.sel.set_head(end + past);
        self.sel.set_anchor(self.sel.head());
        self.refresh_goal_column();
        // `.` replays what the writer meant, which is the reference and not
        // the two letters they typed before Tab finished it. **Only when the
        // recording actually ends with what is being taken back** — Insert may
        // have opened on top of an already-typed `[^4`, and then those
        // characters were never recorded and are somebody else's.
        self.rerecord(&taking, &text);
        self.reference = Some(Walking {
            wrote: Some(text),
            past,
            ..walk
        });
        true
    }
}

/// The trigger the characters before the cursor spell, and what has been typed
/// since it.
///
/// Read backwards from the cursor, so the answer is about where the caret is
/// rather than about the line: `[^1]` further left on the same line is a
/// finished reference and says nothing about this one.
fn trigger(before: &[char]) -> Option<(Refers, String)> {
    let cite = ends_at(before, &['[', '@']).map(|end| (end, Refers::Cite));
    let note = ends_at(before, &['[', '^']).map(|end| (end, Refers::Note));
    let anchor = ends_at(before, &[']', '(', '#']).map(|end| (end, Refers::Anchor));
    let file = ends_at(before, &['[', '[']).map(|end| (end, Refers::File));
    // The latest of the three, because none of them holds another: whichever
    // opened last is the one the caret is inside.
    let (end, refers) = [note, anchor, file, cite]
        .into_iter()
        .flatten()
        .max_by_key(|&(end, _)| end)?;
    let typed: String = before[end..].iter().collect();
    // `[[雨夜#` has gone on from the page to a heading in it.
    if refers == Refers::File {
        if let Some((page, part)) = typed.split_once('#') {
            let page_broken = page
                .chars()
                .any(|c| matches!(c, '[' | ']' | '(' | ')' | '^' | '|'));
            // A heading's words may hold a space, a bracket of its own or a
            // `#`; only what would end the link ends this.
            let part_broken = part.chars().any(|c| matches!(c, '[' | ']' | '|'));
            return (!page_broken && !part_broken).then_some((Refers::Section, typed));
        }
    }
    // None of the three holds a bracket. One turning up means the reference
    // behind it was finished and this caret is somewhere else on the same line.
    //
    // Warning: **A file name may hold a space** — 「卷一 開端.md」 is a file a
    // novelist writes — so a space breaks the other two and not this one.
    let broken = typed.chars().any(|c| {
        matches!(c, '[' | ']' | '(' | ')' | '#' | '^')
            || (c.is_whitespace() && refers != Refers::File)
            || (c == '@' && refers == Refers::Cite)
    });
    match broken {
        true => None,
        false => Some((refers, typed)),
    }
}

/// **Typst's `@`**: the last one before the caret that starts a word, and the
/// key typed since it. `a@b.com` is an address, not a reference.
fn typst_trigger(before: &[char]) -> Option<(Refers, String)> {
    let at = before.iter().rposition(|&c| c == '@')?;
    if at > 0 && (before[at - 1].is_alphanumeric() || matches!(before[at - 1], '.' | '_' | '-')) {
        return None;
    }
    let typed: String = before[at + 1..].iter().collect();
    let key = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '.');
    typed.chars().all(key).then_some((Refers::Label, typed))
}

/// Where the last `pattern` in `text` ends, if it is in there at all.
fn ends_at(text: &[char], pattern: &[char]) -> Option<usize> {
    (pattern.len()..=text.len())
        .rev()
        .find(|&end| &text[end - pattern.len()..end] == pattern)
}

/// A heading as `gd` compares it: its letters and digits, case aside — see
/// `goto_heading_named`.
fn heading_key(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Which block each line of a Markdown text is in — what decides that a `#`
/// in a fence or a note is not a heading, read the way the page's own scan
/// reads them.
fn markdown_blocks(rope: &ropey::Rope) -> Vec<crate::markdown::Block> {
    let mut scanner = crate::markdown::BlockScanner::new();
    let mut note: Option<&'static str> = None;
    let mut blocks = Vec::with_capacity(rope.len_lines());
    for text in rope.lines() {
        let whole = text.to_string();
        if let Some(closer) = note {
            let close = crate::markdown::comment_closes(&whole, closer);
            if let Some(at) = close {
                let rest: String = whole.chars().skip(at + closer.chars().count()).collect();
                note = crate::markdown::comment_left_open(&rest);
            }
            blocks.push(crate::markdown::Block::Comment { close });
            continue;
        }
        let prefix: String = whole.chars().take(crate::markdown::PREFIX).collect();
        let block = scanner.feed(&prefix, whole.chars().count());
        if !block.is_literal() {
            note = crate::markdown::comment_left_open(&whole);
        }
        blocks.push(block);
    }
    blocks
}

/// **What the panel says beside each heading**: its level as the file spells
/// it, and the heading it stands under — `### 渡口 ›`. The parent is left out
/// when it is the file's one top heading, which every other row would repeat.
fn heading_notes(headings: &[(usize, String)]) -> Vec<String> {
    let tops = headings.iter().filter(|(level, _)| *level == 1).count();
    let mut out = Vec::with_capacity(headings.len());
    for (i, (level, _)) in headings.iter().enumerate() {
        let marks = "#".repeat((*level).max(1));
        let parent = headings[..i]
            .iter()
            .rev()
            .find(|(above, _)| above < level)
            .filter(|(above, _)| !(*above == 1 && tops == 1));
        out.push(match parent {
            Some((_, title)) => format!("{marks} {title} ›"),
            None => marks,
        });
    }
    out
}

/// A note's opening words, for the column beside the tag.
fn first_words(body: &str) -> String {
    const KEEP: usize = 24;
    let body = body.trim().replace(['\n', '\r', '\t'], " ");
    match body.chars().count() > KEEP {
        true => format!("{}…", body.chars().take(KEEP).collect::<String>()),
        false => body,
    }
}
