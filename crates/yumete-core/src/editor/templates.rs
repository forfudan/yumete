//! **New-file templates** in the editor: a file opened by a name the disk
//! does not have yet starts from `new.<ext>`, and `:template` puts one in at
//! the caret. What a template is and how it is filled is
//! [`crate::template`]'s.

use std::path::{Path, PathBuf};

use super::Editor;
use crate::buffer::Buffer;
use crate::say;
use crate::template::{Filled, Moment};

/// A filled template written with `ending`, and how many characters into
/// it the caret lands: at `{{cursor}}`, else at the end of the whole when
/// `at_end` and at its start when not.
fn written_with(filled: Filled, ending: &str, at_end: bool) -> (String, usize) {
    let cut = filled.cursor.unwrap_or(match at_end {
        true => filled.text.len(),
        false => 0,
    });
    let before = crate::template::with_ending(&filled.text[..cut], ending);
    let after = crate::template::with_ending(&filled.text[cut..], ending);
    let caret = before.chars().count();
    (before + &after, caret)
}

impl Editor {
    /// Where templates are looked for, each with whether it is the
    /// project's: the project's `.yumete/templates/`, then `templates/`
    /// beside the global `config.toml`.
    pub(super) fn template_folders(&self) -> Vec<(PathBuf, bool)> {
        let mut folders = vec![(self.project_root().join(".yumete").join("templates"), true)];
        if let Some(user) = self.config_file.as_deref().and_then(Path::parent) {
            folders.push((user.join("templates"), false));
        }
        folders
    }

    /// The folders templates are looked for in, as a message names them.
    fn template_folders_said(&self) -> String {
        self.template_folders()
            .iter()
            .map(|(folder, _)| folder.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// **Start a file the disk does not have yet from `new.<ext>`**, when
    /// there is one for its extension; where the caret lands in it, at
    /// `{{cursor}}` or at the top.
    ///
    /// Only a buffer read from nothing at a name that is still nothing,
    /// unlocked: an existing empty file is that file, and a draft brought
    /// back is the writer's text, decided by the caller. The buffer is left
    /// clean, so `:q` loses nothing and nothing reaches the disk before a
    /// save, as vim's skeletons leave it.
    pub(super) fn fill_new_file(&self, buffer: &mut Buffer) -> Option<usize> {
        let path = buffer.path()?.to_path_buf();
        if buffer.disk_stamp().is_some() || buffer.is_readonly() || buffer.rope().len_bytes() > 0 {
            return None;
        }
        let name = path.file_name()?.to_str()?;
        let all = crate::template::list(&self.template_folders());
        let template = crate::template::for_new_file(&all, name)?;
        let raw = std::fs::read_to_string(&template.path).ok()?;
        // Asked last: a file that has come since it was found missing is
        // that file, and gets nothing.
        if path.symlink_metadata().is_ok() {
            return None;
        }
        let title = crate::template::title_of(Some(&path));
        let filled = crate::template::fill(&raw, &title, Moment::now());
        let (text, caret) = written_with(filled, buffer.ending(), false);
        buffer.start_from(&text).then_some(caret)
    }

    /// **`:template [name]`**: the template `name` names, put in at the
    /// caret; bare, a picker of them all.
    pub(super) fn template_command(&mut self, name: &str) {
        let all = crate::template::list(&self.template_folders());
        let name = name.trim();
        if name.is_empty() {
            return self.open_template_picker(all);
        }
        match crate::template::find(&all, name, self.current_buffer().syntax()) {
            Some(found) => {
                let path = found.path.clone();
                self.insert_template(&path);
            }
            None => self.status = say!("template.unknown", name, self.template_folders_said()),
        }
    }

    /// The picker bare `:template` opens: every template, a project's
    /// marked, its text beside the list.
    fn open_template_picker(&mut self, all: Vec<crate::template::Template>) {
        if all.is_empty() {
            self.status = say!("template.none", self.template_folders_said());
            return;
        }
        let mark = say!("template.project-mark");
        let items = all
            .into_iter()
            .map(|t| {
                let shown = match t.project {
                    true => mark.clone(),
                    false => String::new(),
                };
                crate::picker::Item::Template(t.name, t.path, shown)
            })
            .collect();
        let picker = crate::picker::Picker::new(&say!("picker.templates"), items);
        self.show_the_picker(picker);
    }

    /// **The template at `path`, filled and put in at the caret** in place
    /// of the selection when there is one, as one step `u` takes back, with
    /// the buffer's line ending. The caret lands at `{{cursor}}`, else at
    /// the end of what went in.
    pub(super) fn insert_template(&mut self, path: &Path) {
        if self.refuse_readonly() {
            return;
        }
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) => {
                self.status = say!("template.unreadable", path.display(), err);
                return;
            }
        };
        let title = crate::template::title_of(self.current_buffer().path());
        let filled = crate::template::fill(&raw, &title, Moment::now());
        let (text, caret) = written_with(filled, self.current_buffer().ending(), true);
        let (start, end) = match self.has_selection() {
            true => self.selection(),
            false => (self.sel.head(), self.sel.head()),
        };
        self.snapshot();
        if end > start && !self.edit_remove(start..end) {
            return;
        }
        if !self.edit_insert(start, &text) {
            return;
        }
        self.set_cursor(start + caret);
        self.clamp_cursor();
    }
}
