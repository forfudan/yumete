//! **The revision picker** — bare `:git-changed`, and `Space B`.
//!
//! `:git-changed <rev>` lists every file changed since a revision, and a
//! revision is a hash nobody remembers. So the bare command lists the
//! revisions instead: the current branch's commits, newest first, the whole
//! history at once (a list cut short cannot be searched), each row written
//! as `:history` writes a commit, with the branch and tag names on it as
//! `git log --decorate` puts them. A ref whose tip is not in this history
//! is a name on the commit where its line left this one, marked as that.
//!
//! `Enter` on a row is `:git-changed` of it: the changed-files list counting
//! from that commit, and from a split point when the row is one. `A-t` on a
//! split point counts from the branch's tip instead. A query that matches
//! no row is a revision itself (`HEAD~3`, `main@{yesterday}`, `main...`).
//! In the changed-files list `C-o` goes back to the revisions. Nothing here
//! checks out or changes what git holds.

use super::*;
use crate::picker::{Item, Revision};

/// **What a changed-files list counts from**: the revision git is given,
/// and how the list names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Base {
    /// A hash, `name...`, a branch's name, or a revision as typed.
    pub rev: String,
    pub named: Named,
}

/// How a changed-files list names what it counts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Named {
    /// A revision as typed, or a commit by a name on it or its short hash.
    As(String),
    /// Where the line of the branch named left the current branch's.
    Split(String),
    /// The tip of the branch named.
    Tip(String),
}

impl Named {
    /// The name a comparison's column and a message give the base: what
    /// `:git-changed` would be given for it.
    pub(super) fn shown(&self) -> String {
        match self {
            Named::As(name) | Named::Tip(name) => name.clone(),
            Named::Split(name) => format!("{name}..."),
        }
    }

    /// The changed-files list's title, with the base's time.
    fn title(&self, when: &str) -> String {
        match self {
            Named::As(name) => say!("picker.changed-since", name, when),
            Named::Split(name) => say!("picker.changed-since-split", name, when),
            Named::Tip(name) => say!("picker.changed-since-tip", name, when),
        }
    }
}

/// **The comparison `Space B` comes back to**: the base of the changed-files
/// list opened last, and the file opened from it last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Compared {
    pub base: Base,
    pub file: Option<String>,
}

/// What a revision's preview lists, kept for the row under the highlight:
/// the base's time and one line a file, or git's words.
pub(super) type FilesOf = std::rc::Rc<Result<(i64, Vec<String>), String>>;

/// **The base `Enter` (or, `tip`, `A-t`) takes on a row.** The name the
/// query spells whole is the one meant; otherwise a split point counts as
/// one, as `name...`, and a plain name or the short hash names the commit.
/// `A-t` counts from a branch's tip, so it needs a split point on the row.
fn base_of_row(row: &Revision, query: &str, tip: bool) -> Option<Base> {
    let typed = row.labels.iter().find(|(name, _)| name == query.trim());
    let split = row.labels.iter().find(|(_, split)| *split);
    if tip {
        let (name, _) = typed.filter(|(_, split)| *split).or(split)?;
        return Some(Base {
            rev: name.clone(),
            named: Named::Tip(name.clone()),
        });
    }
    Some(match typed.or(split).or(row.labels.first()) {
        Some((name, true)) => Base {
            rev: format!("{name}..."),
            named: Named::Split(name.clone()),
        },
        Some((name, false)) => Base {
            rev: row.hash.clone(),
            named: Named::As(name.clone()),
        },
        None => Base {
            rev: row.hash.clone(),
            named: Named::As(row.short.clone()),
        },
    })
}

/// **The rows of the revision picker**, newest first: the time, the word
/// that says the row is a commit, the names on it in brackets, the first
/// line of the message, and the short hash last.
fn revision_rows(log: &crate::vcs::BranchLog, now: i64) -> Vec<Item> {
    let kind = say!("history.commit");
    let times: Vec<String> = log
        .commits
        .iter()
        .map(|c| super::versions::row_time(c.time, now))
        .collect();
    let wide = times.iter().map(|t| t.chars().count()).max().unwrap_or(0);
    log.commits
        .iter()
        .zip(&times)
        .map(|(c, time)| {
            let labels: Vec<(String, bool)> = log
                .labels
                .iter()
                .filter(|l| l.at == c.hash)
                .map(|l| (l.name.clone(), l.split))
                .collect();
            let written = match labels.is_empty() {
                true => String::new(),
                false => {
                    let names: Vec<String> = labels
                        .iter()
                        .map(|(name, split)| match split {
                            true => say!("vcs.split-label", name),
                            false => name.clone(),
                        })
                        .collect();
                    format!("[{}]", names.join(", "))
                }
            };
            Item::Revision(
                super::versions::commit_row(time, wide, &kind, &written, &c.subject, &c.short),
                Revision {
                    hash: c.hash.clone(),
                    short: c.short.clone(),
                    labels,
                },
            )
        })
        .collect()
}

impl Editor {
    /// **The revision picker** — bare `:git-changed`: the current branch's
    /// commits with the names on them. When git has none to give (no
    /// repository, no commit yet) its words are said and nothing opens.
    pub(super) fn open_revision_picker(&mut self) {
        let log = match crate::vcs::branch_log(&self.working_dir()) {
            Ok(log) => log,
            Err(why) => {
                self.status = say!("diff.git-said", "HEAD", why);
                return;
            }
        };
        let items = revision_rows(&log, self.history_now());
        let mut picker = crate::picker::Picker::new(&say!("picker.revisions"), items);
        picker.root = Some(log.top);
        picker.verbatim = true;
        picker.ordered = true;
        picker.revisions = true;
        // A revision typed whole (`main...`, `HEAD~3`) must not be taken
        // for a scatter of its letters across some message.
        picker.tighten();
        if self.picker.is_some() {
            self.close_picker();
        }
        self.show_the_picker(picker);
    }

    /// **`:git-changed <commit>`**: the changed-files list counting from a
    /// revision as typed.
    pub(super) fn open_changed_since(&mut self, commit: &str) {
        self.open_changed_from(Base {
            rev: commit.to_string(),
            named: Named::As(commit.to_string()),
        });
    }

    /// **The changed-files list counting from `base`**, in place of any
    /// picker open. When git cannot answer, or nothing has changed, that is
    /// said, the picker open stays, and `false` comes back.
    pub(super) fn open_changed_from(&mut self, base: Base) -> bool {
        let shown = base.named.shown();
        let found = match crate::vcs::changed_since(&self.working_dir(), &base.rev) {
            Ok(found) => found,
            Err(why) => {
                self.status = say!("diff.git-said", shown, why);
                return false;
            }
        };
        let renamed = found
            .files
            .iter()
            .filter_map(|f| Some((f.path.clone(), f.was.clone()?)))
            .collect();
        let items = found
            .files
            .into_iter()
            .map(|f| Item::Changed(f.path, Some((f.letter, f.staging))))
            .collect::<Vec<_>>();
        if items.is_empty() && self.buffers.iter().all(|b| !b.is_modified()) {
            self.status = say!("picker.nothing-since", shown);
            return false;
        }
        let when = super::versions::time_in_full(found.when, self.history_now());
        let since = crate::picker::Since {
            commit: shown,
            base: found.base,
            renamed,
        };
        let file = self
            .compared
            .take()
            .filter(|c| c.base == base)
            .and_then(|c| c.file);
        let title = base.named.title(&when);
        self.compared = Some(Compared { base, file });
        if self.picker.is_some() {
            self.close_picker();
        }
        self.show_changed_picker(title, found.top, items, Some(since));
        true
    }

    /// **`Enter` on a revision row**, or `A-t` (`tip`): the changed-files
    /// list from the base the row stands for. A row with no split point has
    /// no tip to count from, and says so.
    pub(super) fn open_revision_row(&mut self, row: &Revision, tip: bool) {
        let query = self
            .picker
            .as_ref()
            .map(|p| p.query().to_string())
            .unwrap_or_default();
        match base_of_row(row, &query, tip) {
            Some(base) => {
                self.open_changed_from(base);
            }
            None => self.status = say!("vcs.no-split-here"),
        }
    }

    /// **`Enter` with no row matching**: the query, a revision as typed.
    pub(super) fn open_typed_revision(&mut self, query: &str) {
        self.open_changed_from(Base {
            rev: query.to_string(),
            named: Named::As(query.to_string()),
        });
    }

    /// **`A-t`**: on a revision row with a split point, the changed-files
    /// list from that branch's tip. Elsewhere it does nothing.
    pub(super) fn open_revision_from_tip(&mut self) {
        if let Some(Item::Revision(_, row)) =
            self.picker.as_ref().and_then(crate::picker::Picker::chosen)
        {
            self.open_revision_row(&row, true);
        }
    }

    /// **`C-o` in a changed-files list for a revision**: the revision picker
    /// again, the highlight on the commit the list counted from.
    pub(super) fn back_to_the_revisions(&mut self) {
        let Some(base) = self
            .picker
            .as_ref()
            .and_then(|p| p.since.as_ref())
            .map(|since| since.base.clone())
        else {
            return;
        };
        self.open_revision_picker();
        if let Some(picker) = self.picker.as_mut().filter(|p| p.revisions) {
            picker.select(|row| matches!(row, Item::Revision(_, r) if r.hash == base));
        }
    }

    /// **`Space B`**: the changed-files list of the revision compared last,
    /// the highlight on the file opened from it last; the revision picker
    /// when nothing has been compared yet.
    pub(super) fn open_changed_since_last(&mut self) {
        let Some(compared) = self.compared.clone() else {
            return self.open_revision_picker();
        };
        if self.open_changed_from(compared.base) {
            if let (Some(file), Some(picker)) = (compared.file, self.picker.as_mut()) {
                picker.select(|row| row.label() == file);
            }
        }
    }

    /// Note that `path` was opened from the changed-files list counting
    /// from `since`, for `Space B` to stand on.
    pub(super) fn note_compared_file(&mut self, since: &crate::picker::Since, path: &str) {
        if let Some(compared) = self
            .compared
            .as_mut()
            .filter(|c| c.base.named.shown() == since.commit)
        {
            compared.file = Some(path.to_string());
        }
    }

    /// **The preview of a revision row**: the files `Enter` would list,
    /// one line each, the letter git gives it before its path (`+` for an
    /// unsaved buffer git names no change in), headed as that list is.
    pub(super) fn revision_preview(&self, row: &Revision, rows: usize) -> (String, Vec<String>) {
        let query = self
            .picker
            .as_ref()
            .map(|p| p.query().to_string())
            .unwrap_or_default();
        let Some(base) = base_of_row(row, &query, false) else {
            return (row.short.clone(), Vec::new());
        };
        let files = self.revision_files(&base.rev);
        match &*files {
            Ok((when, lines)) => {
                let when = super::versions::time_in_full(*when, self.history_now());
                let lines = match lines.is_empty() {
                    true => vec![say!("picker.nothing-since", base.named.shown())],
                    false => lines.iter().take(rows).cloned().collect(),
                };
                (base.named.title(&when), lines)
            }
            Err(why) => (base.named.shown(), vec![why.clone()]),
        }
    }

    /// The files changed since `rev`, as a preview lists them, kept while
    /// the highlight stays on the same base.
    fn revision_files(&self, rev: &str) -> FilesOf {
        if let Some((at, files)) = self.revision_files.borrow().as_ref() {
            if at == rev {
                return files.clone();
            }
        }
        let files = std::rc::Rc::new(crate::vcs::changed_since(&self.working_dir(), rev).map(
            |found| {
                let mut items: Vec<Item> = found
                    .files
                    .into_iter()
                    .map(|f| Item::Changed(f.path, Some((f.letter, f.staging))))
                    .collect();
                self.add_unsaved(&found.top, &mut items);
                let lines = items
                    .iter()
                    .map(|item| match item {
                        Item::Changed(path, Some((letter, _))) => format!("{letter} {path}"),
                        other => format!("+ {}", other.label()),
                    })
                    .collect();
                (found.when, lines)
            },
        ));
        *self.revision_files.borrow_mut() = Some((rev.to_string(), files.clone()));
        files
    }
}
