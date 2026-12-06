//! **A picker's preview, paged off its head.**
//!
//! The pane beside the list shows the head of what the highlight stands on,
//! read no further than the pane needs. `C-f` and `C-b`, and the wheel over
//! the pane, move it through the text. Only then is the rest read: once, on
//! the first of those keys, and kept until the highlight moves to another
//! entry, so the frames and the query's keystrokes that follow read and
//! parse nothing again.
//!
//! **A text past [`PREVIEW_PLAIN_PAST`] is drawn as plain text**: it is not
//! parsed and not coloured, paged or not. A file past it is also never read
//! whole and never held whole, head or page: it is read a chunk at a time
//! as far as the rows asked for, a line longer than a pane could show is
//! broken into rows, and only the rows near the page are kept. So a table
//! of many megabytes, or a file that is one line from end to end, costs
//! what the reader looks at. A page far behind what is kept is read from
//! the top again.
//!
//! **The page is a first row, and it stops at both ends**: the last page
//! is the text's last rows, the first its head. A place in a file (a
//! reference, a symbol) is shown with the rows around it, so paging goes on
//! from what the pane shows: down from its last row, up from its first.
//!
//! **What is known of the highlighted entry is kept while it is the
//! highlighted entry** (`Seen`): the head read for it, whether its file
//! is past the size, whether it has more rows than the pane. Another
//! entry, another root or a closed picker starts from nothing, so no answer
//! outlives what it was an answer about. The hint row reads nothing: it
//! names the paging keys from what the preview drawn last showed.

use super::*;
use crate::picker::Item;
use crate::versions::HistoryMode;

/// **The size past which a preview is plain text**: neither parsed nor
/// coloured, and, for a file, read page by page and never whole.
pub const PREVIEW_PLAIN_PAST: usize = 1 << 20;

/// How many characters one row of a file read page by page holds: more
/// than any pane is wide. A longer line goes on in the next row, so a file
/// of one enormous line is rows like any other and is never held whole.
const LINE_KEEPS: usize = 4096;

/// How much of a file one read takes.
const CHUNK: usize = 64 * 1024;

/// How many rows behind the page are kept of a file read page by page:
/// paging back that far reads nothing, and further back reads the file from
/// its top again.
const ROWS_BEHIND: usize = 512;

/// **What the previews have read**, counted for the tests that say how
/// little a frame, a page or a hint costs: bytes taken from files, files
/// opened, folders listed, and whole texts read for paging.
#[derive(Default)]
pub(super) struct Reads {
    bytes: Cell<usize>,
    files: Cell<usize>,
    folders: Cell<usize>,
    texts: Cell<usize>,
}

impl Reads {
    pub(super) fn bytes(&self, read: usize) {
        self.bytes.set(self.bytes.get() + read);
    }

    pub(super) fn file(&self) {
        self.files.set(self.files.get() + 1);
    }

    pub(super) fn folder(&self) {
        self.folders.set(self.folders.get() + 1);
    }

    fn text(&self) {
        self.texts.set(self.texts.get() + 1);
    }
}

/// A file being read, its bytes counted.
pub(super) struct Counted<'a> {
    file: std::fs::File,
    reads: &'a Reads,
}

impl<'a> Counted<'a> {
    pub(super) fn open(path: &Path, reads: &'a Reads) -> Option<Counted<'a>> {
        let file = std::fs::File::open(path).ok()?;
        reads.file();
        Some(Counted { file, reads })
    }
}

impl std::io::Read for Counted<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let got = self.file.read(into)?;
        self.reads.bytes(got);
        Ok(got)
    }
}

/// Where the preview of one entry has been paged to.
pub(super) struct Paged {
    /// The entry, the reading a `:history` list was in and the folder the
    /// list is of: another entry, reading or folder starts from the head.
    item: Item,
    mode: HistoryMode,
    root: Option<PathBuf>,
    /// The first row the pane shows.
    at: usize,
    /// The entry's text, when it is one that has to be read to be paged.
    text: Option<Text>,
}

impl Paged {
    fn is_of(&self, item: &Item, mode: HistoryMode, root: Option<&Path>) -> bool {
        self.item == *item && self.mode == mode && self.root.as_deref() == root
    }
}

/// **What is known of the highlighted entry's preview**, kept while it is
/// the highlighted entry of this list.
pub(super) struct Seen {
    item: Item,
    mode: HistoryMode,
    root: Option<PathBuf>,
    /// The head of its file as last read: the rows asked for and the rows
    /// read, `None` for what is no text.
    head: Option<(usize, Option<Vec<String>>)>,
    /// The rows around a place in a file that is not open, by the rows
    /// asked for, and whether the file has rows the pane does not show.
    around: Option<(usize, Vec<String>, bool)>,
    /// How large its file is; `None` inside for what is no file to read
    /// (a folder, a pipe, a name with nothing behind it).
    size: Option<Option<u64>>,
    /// Whether the preview drawn last had more rows than its pane.
    more: Option<bool>,
}

/// One page of a paged preview.
pub(super) struct Page {
    pub(super) name: String,
    pub(super) lines: Vec<String>,
    /// Whether the text has rows the pane does not show.
    pub(super) more: bool,
}

/// A text read for paging.
struct Text {
    /// The open buffer it was read from and that buffer's revision; `None`
    /// for a file read from the disk. A text whose source is no longer
    /// this is read again.
    stamp: Option<(u64, u64)>,
    /// What tells this text from every other, for the parse kept of it:
    /// where it came from and what it says.
    mark: u64,
    /// The rows at hand, the first of them row `base` of the text: all of
    /// the text when there is no `tail`.
    lines: Vec<String>,
    base: usize,
    /// A file past [`PREVIEW_PLAIN_PAST`], read as far as has been asked.
    tail: Option<Tail>,
    /// How many rows the text has, once its end has been read.
    total: Option<usize>,
    /// Past [`PREVIEW_PLAIN_PAST`]: drawn as it is.
    plain: bool,
}

/// What the front end needs to draw a paged preview.
pub struct PreviewPage {
    /// Which row of the text the pane's first row is.
    pub first: usize,
    /// What tells this text from any other, when the whole of it is at hand
    /// to be parsed for its colours ([`Editor::with_picker_preview_whole`]).
    /// `None` for a plain text, for rows that are painted one by one (a word
    /// diff) and for a list of names.
    pub whole: Option<u64>,
}

/// **A file being read from its top, a chunk at a time**, in its own
/// encoding, into rows.
struct Tail {
    path: PathBuf,
    file: std::fs::File,
    decoder: encoding_rs::Decoder,
    /// UTF-8 is read strictly: bytes that are not UTF-8 end the text there,
    /// as they end the head of a file. Another encoding reads to the end.
    strict: bool,
    /// How many characters a row holds before the line goes on in the next.
    keeps: usize,
    /// The text decoded and not yet made into rows, and how far into it
    /// the rows have got.
    text: String,
    used: usize,
    /// No more bytes: the file's end, or bytes that are not text.
    ended: bool,
    /// The text ended at bytes that are not text: the line they broke in
    /// is not part of it.
    broken: bool,
    /// How many rows have been made, which line of the file the next row
    /// is of, and whether that row goes on with a line already begun.
    row: usize,
    line: usize,
    inside: bool,
}

impl Tail {
    /// A file as text: UTF-8 when its head reads as that for a line at
    /// least, one of the encodings a head is recognised in otherwise, and
    /// `None` for what is neither — a binary, a directory.
    fn open(path: &Path, keeps: usize, reads: &Reads) -> Option<Tail> {
        use std::io::{Read, Seek};
        let mut file = std::fs::File::open(path).ok()?;
        reads.file();
        let mut head = vec![0u8; 8 * 1024];
        let got = file.read(&mut head).ok()?;
        reads.bytes(got);
        head.truncate(got);
        file.rewind().ok()?;
        let utf8 = match std::str::from_utf8(&head) {
            Ok(_) => true,
            // Cut inside a character at the head's end, or wrong only
            // after a whole line that is right.
            Err(e) => e.error_len().is_none() || head[..e.valid_up_to()].contains(&b'\n'),
        };
        let (decoder, strict) = match utf8 {
            true => (crate::encoding::UTF_8.new_decoder_with_bom_removal(), true),
            false => {
                // A head cut short may end inside a character: end it at a
                // line break, which no trailing byte of these encodings is.
                if got == 8 * 1024 {
                    if let Some(end) = head.iter().rposition(|&b| b == b'\n') {
                        head.truncate(end + 1);
                    }
                }
                let encoding = match crate::encoding::detect(&head) {
                    crate::encoding::Detected::Sure(encoding, _) => encoding,
                    crate::encoding::Detected::Ask(candidates) => *candidates.first()?,
                    crate::encoding::Detected::No => return None,
                };
                (encoding.new_decoder_without_bom_handling(), false)
            }
        };
        Some(Tail {
            path: path.to_path_buf(),
            file,
            decoder,
            strict,
            keeps,
            text: String::new(),
            used: 0,
            ended: false,
            broken: false,
            row: 0,
            line: 0,
            inside: false,
        })
    }

    /// Take the next chunk of the file as text.
    fn fill(&mut self, reads: &Reads) {
        use std::io::Read;
        let mut chunk = vec![0u8; CHUNK];
        let got = self.file.read(&mut chunk).unwrap_or(0);
        reads.bytes(got);
        let last = got == 0;
        let mut bytes = &chunk[..got];
        self.text.clear();
        self.used = 0;
        self.text.reserve(got * 3 + 16);
        let malformed = loop {
            match self.strict {
                true => {
                    let (result, used) = self.decoder.decode_to_string_without_replacement(
                        bytes,
                        &mut self.text,
                        last,
                    );
                    bytes = &bytes[used..];
                    match result {
                        encoding_rs::DecoderResult::InputEmpty => break false,
                        encoding_rs::DecoderResult::OutputFull => self.text.reserve(CHUNK),
                        encoding_rs::DecoderResult::Malformed(..) => break true,
                    }
                }
                false => {
                    let (result, used, _) =
                        self.decoder.decode_to_string(bytes, &mut self.text, last);
                    bytes = &bytes[used..];
                    match result {
                        encoding_rs::CoderResult::InputEmpty => break false,
                        encoding_rs::CoderResult::OutputFull => self.text.reserve(CHUNK),
                    }
                }
            }
        };
        if malformed {
            // What is not text ends the text, and the line it broke in is
            // not part of it.
            let whole_lines = self.text.rfind('\n').map_or(0, |at| at + 1);
            self.broken = whole_lines < self.text.len() || whole_lines == 0;
            self.text.truncate(whole_lines);
        }
        self.ended = last || malformed;
    }

    /// **The next row of the file**, or `None` at its end. A row that is
    /// not `kept` is read past and counted, and comes back empty.
    fn next_row(&mut self, kept: bool, reads: &Reads) -> Option<String> {
        let mut row = String::new();
        let mut held = 0usize;
        loop {
            if self.used >= self.text.len() {
                if !self.ended {
                    self.fill(reads);
                    continue;
                }
                // The last line, when the file does not end in a line
                // break; nothing after a line break, and nothing of a line
                // the text broke off in.
                if held == 0 || self.broken {
                    return None;
                }
                self.row += 1;
                self.line += 1;
                self.inside = false;
                return Some(Self::as_a_row(&row));
            }
            let mut ends = None;
            for (at, c) in self.text[self.used..].char_indices() {
                if c == '\n' {
                    ends = Some((at + 1, true));
                    break;
                }
                // The row is full and the line goes on: in the next row.
                if held >= self.keeps {
                    ends = Some((at, false));
                    break;
                }
                held += 1;
                if kept {
                    row.push(c);
                }
            }
            match ends {
                Some((used, line_ends)) => {
                    self.used += used;
                    self.row += 1;
                    self.line += usize::from(line_ends);
                    self.inside = !line_ends;
                    return Some(Self::as_a_row(&row));
                }
                None => self.used = self.text.len(),
            }
        }
    }

    /// A line as a row of the preview: without the carriage return of a
    /// CRLF file, a TAB as four spaces.
    fn as_a_row(line: &str) -> String {
        line.strip_suffix('\r')
            .unwrap_or(line)
            .replace('\t', "    ")
    }
}

impl Text {
    /// An open buffer's text: what has been typed and not saved is the
    /// truer answer than the disk's.
    fn of_buffer(buffer: &Buffer) -> Text {
        let text = buffer.text();
        let lines: Vec<String> = text.lines().map(|l| l.replace('\t', "    ")).collect();
        let mut hasher = DefaultHasher::new();
        ("buffer", buffer.id(), buffer.revision()).hash(&mut hasher);
        Text {
            stamp: Some((buffer.id(), buffer.revision())),
            mark: hasher.finish(),
            total: Some(lines.len()),
            lines,
            base: 0,
            tail: None,
            plain: text.len() > PREVIEW_PLAIN_PAST,
        }
    }

    /// A file about to be read: nothing of it yet. Past
    /// [`PREVIEW_PLAIN_PAST`] its long lines are broken into rows.
    fn of_file(path: &Path, long: bool, reads: &Reads) -> Option<Text> {
        let keeps = match long {
            true => LINE_KEEPS,
            false => usize::MAX,
        };
        let tail = Tail::open(path, keeps, reads)?;
        Some(Text {
            stamp: None,
            mark: 0,
            lines: Vec::new(),
            base: 0,
            tail: Some(tail),
            total: None,
            plain: long,
        })
    }

    /// Read the whole of a file under [`PREVIEW_PLAIN_PAST`], and mark it
    /// by where it is and what it says: the same name in another folder,
    /// or the same file written again, is another text.
    fn read_whole(&mut self, reads: &Reads) {
        let Some(mut tail) = self.tail.take() else {
            return;
        };
        while let Some(row) = tail.next_row(true, reads) {
            self.lines.push(row);
        }
        self.total = Some(self.lines.len());
        let mut hasher = DefaultHasher::new();
        ("file", &tail.path, &self.lines).hash(&mut hasher);
        self.mark = hasher.finish();
    }

    /// Read the file from its top again: the rows asked for are behind
    /// what is kept. A file that can no longer be read is a text of no
    /// rows.
    fn read_from_the_top(&mut self, reads: &Reads) {
        let again = self
            .tail
            .as_ref()
            .and_then(|tail| Tail::open(&tail.path, tail.keeps, reads));
        self.lines.clear();
        self.base = 0;
        self.total = again.is_none().then_some(0);
        self.tail = again;
    }

    /// **Have the rows from `at` at hand, `rows` of them and one more**,
    /// and answer where the page stands: `at`, or the text's last rows when
    /// `at` is past them. Of a file read page by page only the rows from
    /// [`ROWS_BEHIND`] before the page are kept.
    fn stand_at(&mut self, mut at: usize, rows: usize, reads: &Reads) -> usize {
        let rows = rows.max(1);
        loop {
            if self.tail.is_some() && at < self.base {
                self.read_from_the_top(reads);
            }
            let Some(tail) = self.tail.as_mut() else {
                return at.min(self.lines.len().saturating_sub(rows));
            };
            let keep_from = at.saturating_sub(ROWS_BEHIND);
            if keep_from > self.base {
                let behind = (keep_from - self.base).min(self.lines.len());
                self.lines.drain(..behind);
                self.base += behind;
            }
            while tail.row <= at.saturating_add(rows) {
                let kept = tail.row >= keep_from;
                match tail.next_row(kept, reads) {
                    Some(row) if kept => self.lines.push(row),
                    // Read past: nothing is held, and what is held next
                    // begins after it.
                    Some(_) => self.base = tail.row,
                    None => {
                        self.total = Some(tail.row);
                        break;
                    }
                }
            }
            match self.total {
                Some(total) if at > total.saturating_sub(rows) => {
                    at = total.saturating_sub(rows);
                    if at >= self.base {
                        return at;
                    }
                }
                _ => return at,
            }
        }
    }

    /// **The row a line of the file begins at.** They are the same number
    /// in a text held whole. A file read page by page breaks its long
    /// lines into rows, so it is read to the line, the rows before it kept
    /// as far back as a page reaches.
    fn row_of_line(&mut self, line: usize, reads: &Reads) -> usize {
        if self
            .tail
            .as_ref()
            .is_some_and(|tail| tail.line > line || (tail.line == line && tail.inside))
        {
            self.read_from_the_top(reads);
        }
        let Some(tail) = self.tail.as_mut() else {
            return line.min(self.total.unwrap_or(line));
        };
        loop {
            if tail.line == line && !tail.inside {
                return tail.row;
            }
            match tail.next_row(true, reads) {
                Some(row) => {
                    self.lines.push(row);
                    if self.lines.len() > 2 * ROWS_BEHIND {
                        let behind = self.lines.len() - ROWS_BEHIND;
                        self.lines.drain(..behind);
                        self.base += behind;
                    }
                }
                None => {
                    self.total = Some(tail.row);
                    return tail.row;
                }
            }
        }
    }

    /// Read on until row `upto` is at hand or the text ends.
    fn read_to(&mut self, upto: usize, reads: &Reads) {
        let Some(tail) = self.tail.as_mut() else {
            return;
        };
        while tail.row <= upto {
            match tail.next_row(true, reads) {
                Some(row) => self.lines.push(row),
                None => {
                    self.total = Some(tail.row);
                    break;
                }
            }
        }
    }

    /// `count` rows from row `from`, as many of them as are at hand.
    fn rows(&self, from: usize, count: usize) -> Vec<String> {
        self.lines
            .iter()
            .skip(from.saturating_sub(self.base))
            .take(count)
            .cloned()
            .collect()
    }

    /// Whether row `row` is at hand.
    fn has_row(&self, row: usize) -> bool {
        row >= self.base && row - self.base < self.lines.len()
    }
}

impl Editor {
    /// The pane's rows for the text, told by the front end as it draws: a
    /// page is as long as the pane, and the last page ends at its foot.
    pub fn note_preview_rows(&self, rows: usize) {
        self.preview_rows.set(Some(rows));
    }

    /// **No preview pane is drawn**: hidden, or the window too narrow or
    /// too low for one. The paging keys and the wheel then move nothing and
    /// read nothing, and the hint row does not name them.
    pub fn note_no_preview_pane(&self) {
        self.preview_rows.set(None);
    }

    /// The pane's rows for the text, when a pane with room for text is
    /// drawn.
    pub(super) fn preview_pane_rows(&self) -> Option<usize> {
        self.preview_rows.get().filter(|rows| *rows > 0)
    }

    /// The folder the open picker's list is of.
    fn picker_root(&self) -> Option<&Path> {
        self.picker.as_ref().and_then(|p| p.root.as_deref())
    }

    /// **What is known of `item`'s preview**, which is nothing when the
    /// highlight, the reading or the list's folder is not what it was known
    /// of.
    fn seen_of<R>(&self, item: &Item, with: impl FnOnce(&mut Seen) -> R) -> R {
        let root = self.picker_root();
        let mut seen = self.preview_seen.borrow_mut();
        let same = seen.as_ref().is_some_and(|s| {
            s.item == *item && s.mode == self.history_mode && s.root.as_deref() == root
        });
        if !same {
            *seen = None;
        }
        with(seen.get_or_insert_with(|| Seen {
            item: item.clone(),
            mode: self.history_mode,
            root: root.map(Path::to_path_buf),
            head: None,
            around: None,
            size: None,
            more: None,
        }))
    }

    /// The preview drawn for `item` had more rows than its pane, or not.
    pub(super) fn note_the_preview_has_more(&self, item: &Item, more: Option<bool>) {
        self.seen_of(item, |seen| seen.more = more);
    }

    /// How large the file at `path`, the highlighted entry's, is, and
    /// `None` for what is no file to read: asked of the disk once for the
    /// time the entry is highlighted, and again the next time it is.
    fn file_size(&self, item: &Item, path: &Path) -> Option<u64> {
        self.seen_of(item, |seen| {
            *seen.size.get_or_insert_with(|| {
                std::fs::metadata(path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
            })
        })
    }

    /// Whether that file is past [`PREVIEW_PLAIN_PAST`].
    fn file_is_long(&self, item: &Item, path: &Path) -> bool {
        self.file_size(item, path)
            .is_some_and(|size| size > PREVIEW_PLAIN_PAST as u64)
    }

    /// **The head of the highlighted file, read once**: `rows` rows of it,
    /// kept until the highlight moves off it, a file that is no text kept
    /// as that. A file past [`PREVIEW_PLAIN_PAST`] is read through the
    /// reader its pages are read through, and no further than a pane and a
    /// row, since it is drawn as it is and nothing below the pane is
    /// parsed.
    pub(super) fn file_head(&self, item: &Item, path: &Path, rows: usize) -> Option<Vec<String>> {
        let kept = self.seen_of(item, |seen| {
            seen.head
                .as_ref()
                .filter(|(asked, _)| *asked >= rows)
                .map(|(_, lines)| lines.clone())
        });
        if let Some(lines) = kept {
            return lines;
        }
        let reads = &self.preview_reads;
        let lines = match self.file_size(item, path) {
            None => None,
            Some(size) if size > PREVIEW_PLAIN_PAST as u64 => {
                Text::of_file(path, true, reads).map(|mut text| {
                    let upto = self
                        .preview_pane_rows()
                        .map_or(rows, |pane| rows.min(pane + 1));
                    text.read_to(upto.saturating_sub(1), reads);
                    text.rows(0, upto)
                })
            }
            Some(_) => super::sidebar::head_of_file(path, rows, reads),
        };
        self.seen_of(item, |seen| seen.head = Some((rows, lines.clone())));
        lines
    }

    /// **The rows around a place in a file that is not open, read once**:
    /// `rows / 2` above its line and as many below, and whether the file
    /// has rows beyond them. The file is read as far as those rows and no
    /// further, and the rows are kept until the highlight moves.
    pub(super) fn rows_around(
        &self,
        item: &Item,
        path: &Path,
        line: usize,
        rows: usize,
    ) -> Vec<String> {
        let kept = self.seen_of(item, |seen| {
            seen.around
                .as_ref()
                .filter(|(asked, ..)| *asked == rows)
                .map(|(_, lines, _)| lines.clone())
        });
        if let Some(lines) = kept {
            return lines;
        }
        let reads = &self.preview_reads;
        let text = self
            .file_size(item, path)
            .and_then(|size| Text::of_file(path, size > PREVIEW_PLAIN_PAST as u64, reads));
        let (lines, more) = match text {
            Some(mut text) => {
                let hit = text.row_of_line(line, reads);
                let top = hit.saturating_sub(rows / 2).max(text.base);
                let past = hit + rows / 2 + 1;
                text.read_to(past, reads);
                (text.rows(top, past - top), top > 0 || text.has_row(past))
            }
            None => (Vec::new(), false),
        };
        self.seen_of(item, |seen| seen.around = Some((rows, lines.clone(), more)));
        lines
    }

    /// **Whether an entry's head leaves rows the pane of `pane` rows does
    /// not show.** `len` is how many rows the head came to when one more
    /// than the pane was asked for, `rows` the rows a place was asked
    /// around.
    pub(super) fn head_has_more(
        &self,
        item: &Item,
        len: Option<usize>,
        rows: usize,
        pane: usize,
    ) -> bool {
        match item {
            row if super::versions::is_a_version(row) => self.history_preview_len(row) > pane,
            Item::Place(_, _, line, _) => match self.preview_source(item) {
                Some(buffer) => *line > rows / 2 || buffer.rope().len_lines() > line + rows / 2 + 1,
                None => self.seen_of(item, |seen| {
                    seen.around.as_ref().is_some_and(|(.., more)| *more)
                }),
            },
            _ => len.is_some_and(|len| len > pane),
        }
    }

    /// **`C-f` and `C-b` in a picker: the preview, a page down or up.** A
    /// page keeps one row of the page before it, so the eye has a line to
    /// find its place by.
    pub(super) fn page_picker_preview(&mut self, down: bool) {
        let Some(rows) = self.preview_pane_rows() else {
            return;
        };
        self.scroll_picker_preview(down, rows.saturating_sub(1).max(1));
    }

    /// **Move the preview `lines` down or up**: the paging keys and the
    /// wheel over the pane. The first move on an entry reads its text; the
    /// move stops at the text's last rows and at its head. With no pane
    /// drawn it moves nothing and reads nothing.
    ///
    /// **The first move goes on from what the pane shows.** A head is the
    /// text's first rows. A place's head is the rows around its line, fewer
    /// than a pane when the line is near the top: down starts so that the
    /// last row shown is still in the pane, up so that the first is.
    pub fn scroll_picker_preview(&mut self, down: bool, lines: usize) {
        let Some(rows) = self.preview_pane_rows() else {
            return;
        };
        let Some(picker) = self.picker.as_ref().filter(|p| !p.preview_hidden) else {
            return;
        };
        let Some(item) = picker.chosen() else { return };
        let (mode, root) = (self.history_mode, self.picker_root());
        {
            let mut paged = self.paged.borrow_mut();
            match paged.as_mut().filter(|p| p.is_of(&item, mode, root)) {
                Some(page) => {
                    page.at = match down {
                        true => page.at.saturating_add(lines),
                        false => page.at.saturating_sub(lines),
                    };
                }
                None => {
                    let mut page = Paged {
                        item: item.clone(),
                        mode,
                        root: root.map(Path::to_path_buf),
                        at: 0,
                        text: None,
                    };
                    let (top, last) = match &item {
                        Item::Place(_, _, line, _) => {
                            self.read_the_text(&mut page);
                            let hit = match page.text.as_mut() {
                                Some(text) => text.row_of_line(*line, &self.preview_reads),
                                None => *line,
                            };
                            let top = hit.saturating_sub(rows / 2);
                            (top, (hit + rows / 2).min(top + rows - 1))
                        }
                        // The head is already the top: there is nothing
                        // above it to read the text for.
                        _ if !down => {
                            *paged = None;
                            return;
                        }
                        _ => (0, rows - 1),
                    };
                    page.at = match down {
                        true => (last + 1).saturating_add(lines).saturating_sub(rows),
                        false => top.saturating_sub(lines),
                    };
                    *paged = Some(page);
                }
            }
        }
        // Read as far as the page and stop it at the end now, so a key held
        // down at the foot does not run the page past it.
        let _ = self.paged_preview(&item, rows);
    }

    /// Have the text of a page's entry read, when it is one that is read
    /// to be paged: an open buffer's as it is now, a file's once.
    fn read_the_text(&self, page: &mut Paged) {
        let stamp = self
            .preview_source(&page.item)
            .map(|b| (b.id(), b.revision()));
        if page.text.as_ref().is_none_or(|text| text.stamp != stamp) {
            self.preview_reads.text();
            page.text = self.read_for_paging(&page.item);
        }
    }

    /// **The page of a paged preview**: its heading and `rows` rows from
    /// where the entry was paged to. `None` for an entry that has not been
    /// paged, which is shown by its head, and for one with no text to page.
    pub(super) fn paged_preview(&self, item: &Item, rows: usize) -> Option<Page> {
        let mut paged = self.paged.borrow_mut();
        let page = paged
            .as_mut()
            .filter(|p| p.is_of(item, self.history_mode, self.picker_root()))?;
        let stop = |at: usize, total: usize| at.min(total.saturating_sub(rows.max(1)));
        match item {
            row if super::versions::is_a_version(row) => {
                let total = self.history_preview_len(row);
                page.at = stop(page.at, total);
                let (name, lines) = self.history_preview(row, page.at, rows);
                Some(Page {
                    name,
                    lines,
                    more: total > rows,
                })
            }
            Item::File(..) | Item::Changed(..) | Item::Buffer(..) | Item::Place(..) => {
                self.read_the_text(page);
                let Some(text) = page.text.as_mut() else {
                    *paged = None;
                    return None;
                };
                page.at = text.stand_at(page.at, rows, &self.preview_reads);
                let name = match item {
                    Item::File(path) | Item::Changed(path, _) => path.clone(),
                    Item::Buffer(_, name) => name.clone(),
                    Item::Place(label, ..) => label.clone(),
                    _ => String::new(),
                };
                let more = page.at > 0 || text.has_row(page.at + rows);
                Some(Page {
                    name,
                    lines: text.rows(page.at, rows),
                    more,
                })
            }
            // A folder's entries, a clipboard entry, a session's files: the
            // whole of each is made as its head is, and cut at the page.
            other => {
                let Some((name, all)) = self.preview_head(other.clone(), usize::MAX) else {
                    *paged = None;
                    return None;
                };
                page.at = stop(page.at, all.len());
                let more = all.len() > rows;
                Some(Page {
                    name,
                    lines: all.into_iter().skip(page.at).take(rows).collect(),
                    more,
                })
            }
        }
    }

    /// Where the highlighted entry's preview has been paged to, when it
    /// has: the pane's first row, and whether the whole text is at hand to
    /// be coloured from a parse of all of it.
    pub fn picker_preview_page(&self) -> Option<PreviewPage> {
        let item = self.picker.as_ref()?.chosen()?;
        let paged = self.paged.borrow();
        let page = paged
            .as_ref()
            .filter(|p| p.is_of(&item, self.history_mode, self.picker_root()))?;
        let whole = match (&item, page.text.as_ref()) {
            (row, _) if super::versions::is_a_version(row) => {
                match self.history_text_is_long(row) {
                    true => None,
                    false => self.history_text_rows(row, |key, _| {
                        let mut hasher = DefaultHasher::new();
                        key.hash(&mut hasher);
                        hasher.finish()
                    }),
                }
            }
            (_, Some(text)) if !text.plain && text.tail.is_none() => Some(text.mark),
            _ => None,
        };
        Some(PreviewPage {
            first: page.at,
            whole,
        })
    }

    /// **The whole text of a paged preview**, for the front end to parse
    /// once: asked only when [`PreviewPage::whole`] is a text it has not
    /// parsed yet.
    pub fn with_picker_preview_whole<R>(&self, read: impl FnOnce(&[String]) -> R) -> Option<R> {
        let item = self.picker.as_ref()?.chosen()?;
        if super::versions::is_a_version(&item) {
            return self.history_text_rows(&item, |_, lines| read(lines));
        }
        let paged = self.paged.borrow();
        let text = paged
            .as_ref()
            .filter(|p| p.is_of(&item, self.history_mode, self.picker_root()))?
            .text
            .as_ref()?;
        (text.tail.is_none() && !text.plain).then(|| read(&text.lines))
    }

    /// **Whether the highlighted entry's preview is drawn as plain text**:
    /// a file, a buffer or a version past [`PREVIEW_PLAIN_PAST`], paged or
    /// not.
    pub fn picker_preview_is_plain(&self) -> bool {
        let Some(item) = self.picker.as_ref().and_then(crate::picker::Picker::chosen) else {
            return false;
        };
        if super::versions::is_a_version(&item) {
            return self.history_text_is_long(&item);
        }
        if let Some(buffer) = self.preview_source(&item) {
            return buffer.rope().len_bytes() > PREVIEW_PLAIN_PAST;
        }
        match self.preview_path(&item) {
            Some(path) => self.file_is_long(&item, &path),
            None => false,
        }
    }

    /// **Whether the paging keys would move the highlighted entry's
    /// preview**, for the hint row, which names the keys only then.
    ///
    /// **It reads nothing.** The answer is what the preview drawn last
    /// showed of this entry: more rows than its pane, or a page already
    /// turned. Before a preview of the entry has been drawn, and where no
    /// pane is drawn, the answer is no: a key named that then does nothing
    /// misleads, and a key not yet named is named by the frame that draws
    /// the preview.
    pub fn picker_preview_pages(&self) -> bool {
        if self.preview_pane_rows().is_none() {
            return false;
        }
        let Some(picker) = self.picker.as_ref().filter(|p| !p.preview_hidden) else {
            return false;
        };
        let Some(item) = picker.chosen() else {
            return false;
        };
        let seen = self.preview_seen.borrow();
        seen.as_ref()
            .filter(|s| {
                s.item == item
                    && s.mode == self.history_mode
                    && s.root.as_deref() == self.picker_root()
            })
            .and_then(|s| s.more)
            .unwrap_or(false)
    }

    /// **The highlight has moved, or the picker has gone**: a page, and
    /// everything else known of a preview, belongs to the entry it was read
    /// for, and the next entry starts at its head with nothing known.
    pub(super) fn keep_the_page_of_this_entry(&mut self) {
        let here = self.picker.as_ref().and_then(crate::picker::Picker::chosen);
        let (mode, root) = (self.history_mode, self.picker_root());
        let mut paged = self.paged.borrow_mut();
        if paged
            .as_ref()
            .is_some_and(|p| !here.as_ref().is_some_and(|item| p.is_of(item, mode, root)))
        {
            *paged = None;
        }
        let mut seen = self.preview_seen.borrow_mut();
        if seen.as_ref().is_some_and(|s| {
            Some(&s.item) != here.as_ref() || s.mode != mode || s.root.as_deref() != root
        }) {
            *seen = None;
        }
    }

    /// The picker has closed: nothing known of its previews outlives it.
    pub(super) fn forget_the_previews(&mut self) {
        *self.paged.borrow_mut() = None;
        *self.preview_seen.borrow_mut() = None;
        *self.revision_files.borrow_mut() = None;
    }

    /// **The wheel over a picker's list**: the highlight, `steps` entries
    /// down or up, stopping at the last and the first. The keys go round
    /// from the last entry to the first; a wheel that did would throw the
    /// reader from the foot of a list to its head.
    pub fn wheel_picker_list(&mut self, down: bool, steps: usize) {
        if let Some(picker) = self.picker.as_mut() {
            picker.step_and_stop(down, steps);
        }
        self.keep_the_page_of_this_entry();
    }

    /// The file an entry's preview is of, as a full path.
    fn preview_path(&self, item: &Item) -> Option<PathBuf> {
        match item {
            Item::File(path) | Item::Changed(path, _) => Some(match self.picker_root() {
                Some(root) => root.join(path),
                None => PathBuf::from(path),
            }),
            Item::Place(_, path, ..) => Some(path.clone()),
            _ => None,
        }
    }

    /// The open buffer an entry's preview is read from, when there is one.
    pub(super) fn preview_source(&self, item: &Item) -> Option<&Buffer> {
        match item {
            Item::Buffer(i, _) => self.buffers.get(*i),
            _ => {
                let path = self.preview_path(item)?;
                self.buffers
                    .iter()
                    .find(|b| b.path() == Some(path.as_path()))
            }
        }
    }

    /// The text of a file, a buffer or a place's file, read for paging: the
    /// open buffer's, or the file's from the disk, whole up to
    /// [`PREVIEW_PLAIN_PAST`] and page by page past it.
    fn read_for_paging(&self, item: &Item) -> Option<Text> {
        if let Some(buffer) = self.preview_source(item) {
            // A preview buffer has no text to show.
            return buffer
                .preview_main()
                .is_none()
                .then(|| Text::of_buffer(buffer));
        }
        let path = self.preview_path(item)?;
        let size = std::fs::metadata(&path).ok().filter(|m| m.is_file())?.len();
        let long = size > PREVIEW_PLAIN_PAST as u64;
        let mut text = Text::of_file(&path, long, &self.preview_reads)?;
        if !long {
            text.read_whole(&self.preview_reads);
        }
        Some(text)
    }

    /// How many bytes the previews have read from files, by every way a
    /// preview reads one, for the tests that say a long file is not read
    /// whole and a frame reads nothing again.
    #[doc(hidden)]
    pub fn preview_bytes_read(&self) -> usize {
        self.preview_reads.bytes.get()
    }

    /// How many files the previews have opened, and how many folders they
    /// have listed.
    #[cfg(test)]
    pub fn preview_files_opened(&self) -> usize {
        self.preview_reads.files.get()
    }

    #[cfg(test)]
    pub fn preview_folders_listed(&self) -> usize {
        self.preview_reads.folders.get()
    }

    /// How many times paging has read a text, for the tests that say a
    /// frame reads nothing again.
    #[doc(hidden)]
    pub fn preview_texts_read(&self) -> usize {
        self.preview_reads.texts.get()
    }

    /// How many rows of the paged text are held, for the tests that say a
    /// long file is not held whole.
    #[cfg(test)]
    pub fn preview_rows_held(&self) -> usize {
        self.paged
            .borrow()
            .as_ref()
            .and_then(|p| p.text.as_ref())
            .map_or(0, |text| text.lines.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("yumete-preview-page-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::canonicalize(&dir).unwrap()
    }

    /// The file picker of `ed`, opened and `long` typed into it, with a
    /// pane of twenty rows.
    fn pick_long(ed: &mut Editor) {
        ed.on_key(Key::Char(' '));
        ed.on_key(Key::Char('f'));
        ed.wait_for_the_picker();
        for c in "long".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.note_preview_rows(20);
    }

    /// A scratch folder holding `long.txt` of `rows` numbered rows and a
    /// short `other.txt`, with the file picker open on it and `long` typed.
    fn picker_on_a_long_file(name: &str, rows: usize) -> (PathBuf, Editor) {
        let dir = scratch(name);
        let text: String = (0..rows).map(|n| format!("row {n:05}\n")).collect();
        std::fs::write(dir.join("long.txt"), text).unwrap();
        std::fs::write(dir.join("other.txt"), "a short one\n").unwrap();
        let mut ed = Editor::new();
        ed.set_root(&dir);
        ed.open_file(dir.join("other.txt")).unwrap();
        pick_long(&mut ed);
        (dir, ed)
    }

    /// The query, typed over.
    fn retype(ed: &mut Editor, name: &str) {
        for _ in 0..8 {
            ed.on_key(Key::Backspace);
        }
        for c in name.chars() {
            ed.on_key(Key::Char(c));
        }
    }

    fn first_row(ed: &Editor) -> String {
        ed.picker_preview(20)
            .expect("a preview")
            .1
            .first()
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the hint row names the keys that page the preview.
    fn hint_names_paging(ed: &Editor) -> bool {
        format!("{:?}", ed.hint()).contains("C-f")
    }

    #[test]
    fn the_preview_pages_past_its_head_and_stops_at_both_ends() {
        let (_dir, mut ed) = picker_on_a_long_file("ends", 500);
        assert_eq!(first_row(&ed), "row 00000");
        assert!(
            ed.picker_preview_page().is_none(),
            "not paged until a key asks"
        );
        assert_eq!(ed.preview_texts_read(), 0, "and nothing read for it");

        // A page is the pane less the one row kept from the page before.
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00019");
        assert_eq!(ed.picker_preview_page().map(|p| p.first), Some(19));
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00038");

        // Frames between keys read nothing again.
        let read = ed.preview_bytes_read();
        for _ in 0..5 {
            let _ = ed.picker_preview(20);
        }
        assert_eq!(ed.preview_texts_read(), 1, "the text is read once");
        assert_eq!(ed.preview_bytes_read(), read);

        // The foot: the last page is the last twenty rows, however long
        // the key is held.
        for _ in 0..60 {
            ed.on_key(Key::Ctrl('f'));
        }
        let (_, page) = ed.picker_preview(20).unwrap();
        assert_eq!(page.len(), 20);
        assert_eq!(page.first().map(String::as_str), Some("row 00480"));
        assert_eq!(page.last().map(String::as_str), Some("row 00499"));
        // One page up from the foot is one page, not sixty.
        ed.on_key(Key::Ctrl('b'));
        assert_eq!(first_row(&ed), "row 00461");

        // The head, and no further.
        for _ in 0..60 {
            ed.on_key(Key::Ctrl('b'));
        }
        assert_eq!(first_row(&ed), "row 00000");
        assert_eq!(ed.preview_texts_read(), 1);
    }

    #[test]
    fn another_entry_starts_at_its_head() {
        let (_dir, mut ed) = picker_on_a_long_file("moves", 500);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00019");
        // Off the entry and back onto it: the page was that visit's.
        retype(&mut ed, "other");
        retype(&mut ed, "long");
        assert_eq!(first_row(&ed), "row 00000");
        assert!(ed.picker_preview_page().is_none());
        // A query that leaves the highlight on another entry.
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00019");
        retype(&mut ed, "other");
        assert_eq!(first_row(&ed), "a short one");
        // Nothing above a head to page to, and no text read to find out.
        let read = ed.preview_texts_read();
        ed.on_key(Key::Ctrl('b'));
        assert!(ed.picker_preview_page().is_none());
        assert_eq!(ed.preview_texts_read(), read);
    }

    #[test]
    fn a_text_under_the_limit_is_whole_for_its_colours() {
        let (_dir, mut ed) = picker_on_a_long_file("whole", 500);
        assert!(!ed.picker_preview_is_plain());
        ed.on_key(Key::Ctrl('f'));
        let page = ed.picker_preview_page().expect("paged");
        let stamp = page.whole.expect("the whole text is at hand");
        assert_eq!(ed.with_picker_preview_whole(|lines| lines.len()), Some(500));
        // The same text is the same stamp, frame after frame.
        let _ = ed.picker_preview(20);
        assert_eq!(ed.picker_preview_page().and_then(|p| p.whole), Some(stamp));
    }

    #[test]
    fn a_file_past_the_limit_is_plain_and_never_read_or_held_whole() {
        // About 3 MB of rows.
        let (dir, mut ed) = picker_on_a_long_file("long", 300_000);
        let size = std::fs::metadata(dir.join("long.txt")).unwrap().len() as usize;
        assert!(size > 2 * PREVIEW_PLAIN_PAST);
        assert!(ed.picker_preview_is_plain(), "plain before it is paged too");

        // Its head, as a frame asks for it with the rows a coloured head
        // is read on past the pane: one chunk of the file, read once.
        let head = ed.picker_preview(20 + 300).expect("a head");
        assert_eq!(head.1.first().map(String::as_str), Some("row 00000"));
        assert!(
            ed.preview_bytes_read() <= 2 * CHUNK,
            "the head read {} of {size}",
            ed.preview_bytes_read()
        );
        let read = ed.preview_bytes_read();
        let _ = ed.picker_preview(20 + 300);
        let _ = ed.hint();
        assert_eq!(
            ed.preview_bytes_read(),
            read,
            "and a second frame reads nothing"
        );

        ed.on_key(Key::Ctrl('f'));
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00038");
        let page = ed.picker_preview_page().expect("paged");
        assert_eq!(page.whole, None, "nothing to parse");
        assert_eq!(ed.with_picker_preview_whole(|lines| lines.len()), None);
        assert!(
            ed.preview_bytes_read() <= 4 * CHUNK,
            "read {} of {size}",
            ed.preview_bytes_read()
        );
        // Up again reads nothing more.
        let read = ed.preview_bytes_read();
        ed.on_key(Key::Ctrl('b'));
        assert_eq!(first_row(&ed), "row 00019");
        assert_eq!(ed.preview_bytes_read(), read);

        // Far into it: read as far as the page, and only the rows near the
        // page held.
        ed.scroll_picker_preview(true, 250_000);
        assert_eq!(first_row(&ed), "row 250019");
        assert!(
            ed.preview_bytes_read() < size,
            "read {} of {size}",
            ed.preview_bytes_read()
        );
        assert!(
            ed.preview_rows_held() <= ROWS_BEHIND + 64,
            "{} rows held",
            ed.preview_rows_held()
        );
        // A page back is among the rows kept.
        let read = ed.preview_bytes_read();
        ed.on_key(Key::Ctrl('b'));
        assert_eq!(first_row(&ed), "row 250000");
        assert_eq!(ed.preview_bytes_read(), read);
        // Far back is behind them: read from the top again, to there.
        ed.scroll_picker_preview(false, 200_000);
        assert_eq!(first_row(&ed), "row 50000");
        assert!(ed.preview_rows_held() <= ROWS_BEHIND + 64);
        // And the foot is the file's last rows.
        ed.scroll_picker_preview(true, 10_000_000);
        let (_, page) = ed.picker_preview(20).unwrap();
        assert_eq!(page.first().map(String::as_str), Some("row 299980"));
        assert_eq!(page.last().map(String::as_str), Some("row 299999"));
        assert!(ed.preview_rows_held() <= ROWS_BEHIND + 64);
    }

    #[test]
    fn a_file_of_one_enormous_line_is_rows_and_never_held_whole() {
        let (dir, mut ed) = picker_on_a_long_file("line", 10);
        ed.on_key(Key::Esc);
        let size = 3 * PREVIEW_PLAIN_PAST;
        std::fs::write(dir.join("long.txt"), "x".repeat(size)).unwrap();
        pick_long(&mut ed);
        // The head is the pane's rows of it and a row, not the line.
        let (_, head) = ed.picker_preview(20 + 300).expect("a head");
        assert_eq!(head.len(), 21);
        assert!(head.iter().all(|row| row.chars().count() == LINE_KEEPS));
        assert!(
            ed.preview_bytes_read() <= 3 * CHUNK,
            "the head read {} of {size}",
            ed.preview_bytes_read()
        );
        // And it pages, a row a row, to its end.
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(ed.picker_preview_page().map(|p| p.first), Some(19));
        assert!(
            ed.preview_bytes_read() <= 6 * CHUNK,
            "a page read {} of {size}",
            ed.preview_bytes_read()
        );
        ed.scroll_picker_preview(true, 10_000_000);
        let rows = size / LINE_KEEPS;
        assert_eq!(ed.picker_preview_page().map(|p| p.first), Some(rows - 20));
        assert!(ed.preview_rows_held() <= ROWS_BEHIND + 64);
    }

    #[test]
    fn what_is_no_text_has_no_page_and_is_read_once() {
        let (dir, mut ed) = picker_on_a_long_file("binary", 10);
        ed.on_key(Key::Esc);
        std::fs::write(
            dir.join("long.txt"),
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\0\xff\xfe\xfd\x80\x81".repeat(4000),
        )
        .unwrap();
        pick_long(&mut ed);
        let before = ed.picker_preview(20);
        assert_eq!(before, None, "a binary has no preview");
        // That it is no text is kept: the frames after open nothing.
        let (opened, read) = (ed.preview_files_opened(), ed.preview_bytes_read());
        for _ in 0..3 {
            assert_eq!(ed.picker_preview(20), None);
            assert!(!hint_names_paging(&ed));
        }
        assert_eq!(
            (ed.preview_files_opened(), ed.preview_bytes_read()),
            (opened, read)
        );
        ed.on_key(Key::Ctrl('f'));
        assert!(ed.picker_preview_page().is_none());
        assert_eq!(ed.picker_preview(20), before);
    }

    #[test]
    fn an_open_buffer_edited_between_pages_is_read_again() {
        let (dir, mut ed) = picker_on_a_long_file("buffer", 500);
        ed.on_key(Key::Esc);
        ed.open_file(dir.join("long.txt")).unwrap();
        pick_long(&mut ed);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00019");
        let stamp = ed.picker_preview_page().and_then(|p| p.whole);
        // The buffer changes under the picker: the page stays where it
        // was, and shows the buffer as it is now.
        let at = ed
            .buffers
            .iter()
            .position(|b| b.path() == Some(dir.join("long.txt").as_path()))
            .unwrap();
        let line = ed.buffers[at].rope().line_to_char(19);
        ed.buffers[at].snapshot(0);
        let _ = ed.buffers[at].rewrite(line..line + 3, "ROW");
        assert_eq!(first_row(&ed), "ROW 00019");
        assert_ne!(
            ed.picker_preview_page().and_then(|p| p.whole),
            stamp,
            "another text to colour"
        );
        assert_eq!(ed.preview_texts_read(), 2);
    }

    /// A list of one place in `path`, with a pane of twenty rows.
    fn place_in(ed: &mut Editor, path: &Path, line: usize) {
        let place = Item::Place(
            format!("long.txt:{}", line + 1),
            path.to_path_buf(),
            line,
            0,
        );
        ed.show_the_picker(crate::picker::Picker::new("places", vec![place]));
        ed.note_preview_rows(20);
    }

    #[test]
    fn a_place_pages_from_the_rows_around_it() {
        let (dir, mut ed) = picker_on_a_long_file("place", 500);
        ed.on_key(Key::Esc);
        let path = dir.join("long.txt");
        place_in(&mut ed, &path, 200);
        // Around the line: ten above it.
        assert_eq!(first_row(&ed), "row 00190");
        // The file is not open: read once for those rows and kept.
        let (opened, read) = (ed.preview_files_opened(), ed.preview_bytes_read());
        for _ in 0..3 {
            assert_eq!(first_row(&ed), "row 00190");
            let _ = ed.hint();
        }
        assert_eq!(
            (ed.preview_files_opened(), ed.preview_bytes_read()),
            (opened, read)
        );
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00209");
        assert_eq!(
            ed.with_picker_preview_whole(|lines| lines.len()),
            Some(500),
            "coloured from the whole file"
        );
        // Up from a place goes above it, which its head never showed.
        ed.on_key(Key::Ctrl('b'));
        ed.on_key(Key::Ctrl('b'));
        assert_eq!(first_row(&ed), "row 00171");
    }

    #[test]
    fn the_first_page_from_a_place_goes_on_from_what_the_pane_showed() {
        let (dir, mut ed) = picker_on_a_long_file("near", 500);
        ed.on_key(Key::Esc);
        let path = dir.join("long.txt");
        // Near the top the head is short: the rows down to ten below the
        // line, and none above the file's first.
        place_in(&mut ed, &path, 3);
        let (_, head) = ed.picker_preview(20).unwrap();
        assert_eq!(head.first().map(String::as_str), Some("row 00000"));
        assert_eq!(head.last().map(String::as_str), Some("row 00013"));
        // A page down begins at the last row shown: none is jumped over.
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00013");
        ed.on_key(Key::Esc);
        // The wheel, by three: the rows shown stay, and the pane fills.
        place_in(&mut ed, &path, 3);
        ed.scroll_picker_preview(true, 3);
        let (_, page) = ed.picker_preview(20).unwrap();
        assert_eq!(page.first().map(String::as_str), Some("row 00000"));
        assert_eq!(page.last().map(String::as_str), Some("row 00019"));
        ed.on_key(Key::Esc);
        // A page up from a place in the middle ends at the first row shown.
        place_in(&mut ed, &path, 200);
        ed.on_key(Key::Ctrl('b'));
        let (_, page) = ed.picker_preview(20).unwrap();
        assert_eq!(page.last().map(String::as_str), Some("row 00190"));
        ed.on_key(Key::Esc);
        // The same in an open buffer, whose rows are its lines.
        ed.open_file(&path).unwrap();
        place_in(&mut ed, &path, 3);
        assert_eq!(
            ed.picker_preview(20).unwrap().1.last().map(String::as_str),
            Some("row 00013")
        );
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00013");
    }

    #[test]
    fn a_place_deep_in_a_long_file_is_read_once_and_not_held() {
        let (dir, mut ed) = picker_on_a_long_file("deep", 300_000);
        ed.on_key(Key::Esc);
        let path = dir.join("long.txt");
        let size = std::fs::metadata(&path).unwrap().len() as usize;
        place_in(&mut ed, &path, 250_000);
        assert_eq!(first_row(&ed), "row 249990");
        // Read to the place and no further, once.
        let read = ed.preview_bytes_read();
        assert!(read < size, "read {read} of {size}");
        for _ in 0..3 {
            assert_eq!(first_row(&ed), "row 249990");
            let _ = ed.hint();
        }
        assert_eq!(
            ed.preview_bytes_read(),
            read,
            "the frames after read nothing"
        );
        // Paged, it is the rows near the page that are held.
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 250009");
        assert!(ed.picker_preview_is_plain());
        assert!(
            ed.preview_rows_held() <= 2 * ROWS_BEHIND + 64,
            "{} rows held",
            ed.preview_rows_held()
        );
        ed.on_key(Key::Ctrl('b'));
        ed.on_key(Key::Ctrl('b'));
        assert_eq!(first_row(&ed), "row 249971");
    }

    #[test]
    fn a_folder_pages_through_its_entries_and_is_listed_once_a_frame() {
        let dir = scratch("folder");
        std::fs::create_dir_all(dir.join("many")).unwrap();
        for n in 0..60 {
            std::fs::write(dir.join("many").join(format!("f{n:02}.txt")), "x\n").unwrap();
        }
        let mut ed = Editor::new();
        ed.set_root(&dir);
        let mut picker =
            crate::picker::Picker::new("folders", vec![Item::Dir("many/".to_string())]);
        picker.root = Some(dir.clone());
        ed.show_the_picker(picker);
        ed.note_preview_rows(20);
        assert_eq!(first_row(&ed), "f00.txt");
        // The hint asks nothing of the disk: one listing a frame.
        let listed = ed.preview_folders_listed();
        assert!(hint_names_paging(&ed));
        let _ = ed.hint();
        assert_eq!(ed.preview_folders_listed(), listed);
        let _ = ed.picker_preview(20);
        assert_eq!(ed.preview_folders_listed(), listed + 1);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "f19.txt");
        for _ in 0..10 {
            ed.on_key(Key::Ctrl('f'));
        }
        assert_eq!(first_row(&ed), "f40.txt");
    }

    #[test]
    fn the_wheel_moves_the_preview_by_lines_and_the_list_without_going_round() {
        let (_dir, mut ed) = picker_on_a_long_file("wheel", 500);
        ed.scroll_picker_preview(true, 3);
        assert_eq!(first_row(&ed), "row 00003");
        ed.scroll_picker_preview(false, 9);
        assert_eq!(first_row(&ed), "row 00000");

        // The list: two files match nothing typed, and the wheel stops at
        // each end where the keys go round.
        for _ in 0..4 {
            ed.on_key(Key::Backspace);
        }
        let count = ed.picker().unwrap().matches().len();
        assert!(count >= 2);
        ed.wheel_picker_list(true, 50);
        assert_eq!(ed.picker().unwrap().selected(), count - 1);
        ed.wheel_picker_list(true, 1);
        assert_eq!(ed.picker().unwrap().selected(), count - 1, "no going round");
        ed.wheel_picker_list(false, 50);
        assert_eq!(ed.picker().unwrap().selected(), 0);
        ed.wheel_picker_list(false, 1);
        assert_eq!(ed.picker().unwrap().selected(), 0);
    }

    #[test]
    fn the_hint_names_the_paging_keys_from_the_preview_drawn_and_reads_nothing() {
        let (_dir, mut ed) = picker_on_a_long_file("hint", 500);
        // Before a preview of the entry has been drawn the hint has
        // nothing to go by, and it does not go to the disk to find out.
        let (opened, read) = (ed.preview_files_opened(), ed.preview_bytes_read());
        assert!(!hint_names_paging(&ed));
        assert_eq!(
            (ed.preview_files_opened(), ed.preview_bytes_read()),
            (opened, read)
        );
        // Drawn, the head overflows the pane.
        let _ = ed.picker_preview(20 + 300);
        assert!(hint_names_paging(&ed));
        let read = ed.preview_bytes_read();
        let _ = ed.hint();
        assert_eq!(ed.preview_bytes_read(), read);
        // Another entry: nothing known of it yet, then one line that fits.
        retype(&mut ed, "other");
        assert!(!hint_names_paging(&ed));
        let _ = ed.picker_preview(20 + 300);
        assert!(!hint_names_paging(&ed), "one line fits the pane");
        // Back on the long one, paged to its foot: there is a page above.
        retype(&mut ed, "long");
        let _ = ed.picker_preview(20 + 300);
        ed.scroll_picker_preview(true, 10_000);
        let _ = ed.picker_preview(20);
        assert!(hint_names_paging(&ed));
        // A hidden pane has none.
        ed.on_key(Key::Ctrl('t'));
        assert!(!hint_names_paging(&ed));
    }

    #[test]
    fn with_no_pane_the_keys_read_nothing_and_are_not_named() {
        let (_dir, mut ed) = picker_on_a_long_file("no-pane", 500);
        let _ = ed.picker_preview(20 + 300);
        assert!(hint_names_paging(&ed));
        // The window too narrow for a pane, say: the front end draws none.
        ed.note_no_preview_pane();
        assert!(!hint_names_paging(&ed));
        let (texts, read) = (ed.preview_texts_read(), ed.preview_bytes_read());
        ed.on_key(Key::Ctrl('f'));
        ed.scroll_picker_preview(true, 3);
        assert!(ed.picker_preview_page().is_none());
        assert_eq!(
            (ed.preview_texts_read(), ed.preview_bytes_read()),
            (texts, read)
        );
        // The same for a pane hidden with `C-t`.
        ed.note_preview_rows(20);
        ed.on_key(Key::Ctrl('t'));
        ed.on_key(Key::Ctrl('f'));
        assert!(ed.picker_preview_page().is_none());
        assert_eq!(
            (ed.preview_texts_read(), ed.preview_bytes_read()),
            (texts, read)
        );
    }

    #[test]
    fn two_files_of_one_name_in_two_folders_are_two_texts() {
        let dir = scratch("twins");
        for (folder, word) in [("a", "alpha"), ("b", "beta")] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            let text: String = (0..200).map(|n| format!("{word} {n:03}\n")).collect();
            std::fs::write(dir.join(folder).join("notes.py"), text).unwrap();
        }
        std::fs::write(dir.join("here.txt"), "here\n").unwrap();
        let mut ed = Editor::new();
        ed.set_root(&dir);
        ed.open_file(dir.join("here.txt")).unwrap();
        // The folder picker: into `a/`, onto its `notes.py`, and a page.
        let into = |ed: &mut Editor, name: &str| {
            for c in name.chars() {
                ed.on_key(Key::Char(c));
            }
            ed.on_key(Key::Enter);
            ed.note_preview_rows(20);
        };
        ed.on_key(Key::Char(' '));
        ed.on_key(Key::Char('e'));
        into(&mut ed, "a/");
        for c in "notes".chars() {
            ed.on_key(Key::Char(c));
        }
        assert_eq!(first_row(&ed), "alpha 000");
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "alpha 019");
        let first = ed
            .picker_preview_page()
            .and_then(|p| p.whole)
            .expect("a text to parse");
        // Out, into `b/`, onto the file of the same name there.
        retype(&mut ed, "");
        into(&mut ed, "../");
        into(&mut ed, "b/");
        for c in "notes".chars() {
            ed.on_key(Key::Char(c));
        }
        assert_eq!(first_row(&ed), "beta 000", "its head, not the other's page");
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "beta 019");
        let second = ed
            .picker_preview_page()
            .and_then(|p| p.whole)
            .expect("a text to parse");
        assert_ne!(first, second, "another text is another parse");
    }

    #[test]
    fn a_file_written_again_between_two_visits_is_another_text() {
        let (dir, mut ed) = picker_on_a_long_file("again", 500);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00019");
        let first = ed
            .picker_preview_page()
            .and_then(|p| p.whole)
            .expect("a text to parse");
        // Off it, the file written again, and back onto it.
        retype(&mut ed, "other");
        let _ = ed.picker_preview(20);
        let text: String = (0..500).map(|n| format!("new {n:05}\n")).collect();
        std::fs::write(dir.join("long.txt"), text).unwrap();
        retype(&mut ed, "long");
        assert_eq!(first_row(&ed), "new 00000", "its head is read again");
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "new 00019");
        let second = ed
            .picker_preview_page()
            .and_then(|p| p.whole)
            .expect("a text to parse");
        assert_ne!(first, second, "what it says is part of what it is");
    }

    #[test]
    fn whether_a_file_is_past_the_limit_is_asked_again_for_each_visit() {
        let (dir, mut ed) = picker_on_a_long_file("grows", 500);
        let _ = ed.picker_preview(20);
        assert!(!ed.picker_preview_is_plain());
        // It grows past the limit while the highlight is elsewhere.
        retype(&mut ed, "other");
        assert!(!ed.picker_preview_is_plain());
        let text: String = (0..300_000).map(|n| format!("row {n:05}\n")).collect();
        std::fs::write(dir.join("long.txt"), &text).unwrap();
        retype(&mut ed, "long");
        assert!(ed.picker_preview_is_plain(), "asked again on coming back");
        // And the answer does not outlive the picker.
        ed.on_key(Key::Esc);
        std::fs::write(dir.join("long.txt"), "short again\n").unwrap();
        pick_long(&mut ed);
        assert!(!ed.picker_preview_is_plain());
        assert_eq!(first_row(&ed), "short again");
    }

    #[test]
    fn what_is_known_of_one_entry_is_not_known_of_the_next() {
        let (dir, mut ed) = picker_on_a_long_file("next", 500);
        ed.on_key(Key::Esc);
        std::fs::write(dir.join("second.txt"), "the second one\n").unwrap();
        ed.on_key(Key::Char(' '));
        ed.on_key(Key::Char('f'));
        ed.wait_for_the_picker();
        ed.note_preview_rows(20);
        // The highlight put on a name with no key pressed, as when rows
        // arrive late and the list moves under it.
        let stand_on = |ed: &mut Editor, name: &str| {
            let picker = ed.picker.as_mut().unwrap();
            let at = picker
                .matches()
                .iter()
                .position(|item| item.label() == name)
                .expect("listed");
            let here = picker.selected();
            picker.step_and_stop(at > here, at.abs_diff(here));
            assert_eq!(
                picker
                    .chosen()
                    .map(|item| item.label().to_string())
                    .as_deref(),
                Some(name)
            );
        };
        stand_on(&mut ed, "long.txt");
        assert_eq!(first_row(&ed), "row 00000");
        assert!(hint_names_paging(&ed));
        // Neither file is open: each head is read from the disk for
        // itself, and nothing is known of the second until it is drawn.
        stand_on(&mut ed, "second.txt");
        assert!(!hint_names_paging(&ed));
        assert_eq!(first_row(&ed), "the second one");
        assert!(!hint_names_paging(&ed));
        stand_on(&mut ed, "long.txt");
        assert!(!hint_names_paging(&ed), "nor of the first, come back to");
        assert_eq!(first_row(&ed), "row 00000");
        assert!(hint_names_paging(&ed));
    }

    #[test]
    fn the_paging_keys_are_the_same_under_vim_and_can_be_bound_anew() {
        use yumete_cjk::actions::Place;
        let (_dir, mut ed) = picker_on_a_long_file("keys", 500);
        ed.on_key(Key::Esc);
        ed.set_key_preset(yumete_cjk::KeyPreset::Vim);
        pick_long(&mut ed);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(first_row(&ed), "row 00019");
        ed.on_key(Key::Ctrl('b'));
        assert_eq!(first_row(&ed), "row 00000");
        assert_eq!(
            ed.picker().map(|p| p.query().to_string()).as_deref(),
            Some("long"),
            "neither is typed"
        );
        ed.on_key(Key::Esc);

        // The reader's own keys for the two, named on the hint row.
        let lines: HashMap<String, String> =
            [("C-j", "page_preview_down"), ("C-k", "page_preview_up")]
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
        ed.set_place_bindings(Place::Picker, lines);
        pick_long(&mut ed);
        let _ = ed.picker_preview(20 + 300);
        ed.on_key(Key::Ctrl('j'));
        assert_eq!(first_row(&ed), "row 00019");
        ed.on_key(Key::Ctrl('k'));
        assert_eq!(first_row(&ed), "row 00000");
        let hint = format!("{:?}", ed.hint());
        assert!(hint.contains("C-j"), "{hint}");
    }

    #[test]
    fn the_command_palette_reads_the_two_keys_as_the_prompt_does() {
        use yumete_cjk::actions::Place;
        let mut ed = Editor::new();
        let lines: HashMap<String, String> = [("C-b", "move_char_left")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        ed.set_place_bindings(Place::Prompt, lines);
        // The reader's `C-b` for the prompt moves the caret on the `::`
        // line, which has no preview to page.
        for c in "::wrap".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Ctrl('b'));
        ed.on_key(Key::Char('X'));
        assert_eq!(ed.prompt(), Some(("::", "wraXp")));
        // And a key nothing names there is a key nothing names: the list
        // goes back to its first row, as for any other.
        ed.on_key(Key::Esc);
        assert_eq!(ed.mode(), Mode::Normal);
        for c in "::wrap".chars() {
            ed.on_key(Key::Char(c));
        }
        ed.on_key(Key::Tab);
        ed.on_key(Key::Tab);
        assert_eq!(ed.lookfor_focus, 2);
        ed.on_key(Key::Ctrl('f'));
        assert_eq!(ed.lookfor_focus, 0);
        assert_eq!(ed.prompt(), Some(("::", "wrap")), "and it types nothing");
    }
}
