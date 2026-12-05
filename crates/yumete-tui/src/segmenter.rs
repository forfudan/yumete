use super::*;

/// The reading a launch puts off until the page is on the screen.
///
/// The language data is 14 MB and, read cold, is most of what「開個檔案要幾
/// 秒」 was: none of it is needed to *draw* the first page — it is needed by
/// `w`, by the word overlay, and by typing 漢字, all of which are at least one
/// keystroke away. It cannot be read on another thread (yume's engine holds
/// `Rc`s and is not `Send`), so it is read here, after the first frame, where
/// the wait is something the reader watches finish rather than something they
/// wait through in front of a blank terminal.
pub type Deferred = Box<dyn FnOnce(&mut ImeSession) -> String>;

/// The dictionary that decides where one word ends and the next begins.
///
/// **Best first**, and one copy of the answer: the start-up path and
/// `:word-list reload` both ask here, so both know about the language model.
///
/// 1. Yume's own language model — over a million weighted entries in both
///    scripts, already loaded with the IME and shared by reference. The
///    binary carries it, so this is the answer everywhere but in a build
///    that could not fetch the tables.
/// 2. A `segmentation.txt` the reader wrote, in the data directory.
/// 3. One 漢字 at a time (there is no compact bundled list).
///
/// `level` is `:word-level`, applied to whichever of the three it settled on.
pub fn choose_words(ime: &ImeSession, level: yumete_cjk::WordLevel) -> Box<dyn Segmenter> {
    let yume = ime.segmenter();
    let mut words: Box<dyn Segmenter> = if yume.is_available() {
        Box::new(yume)
    } else if let Some(written) = read_word_list() {
        Box::new(written)
    } else {
        Box::new(yumete_core::DictionarySegmenter::one_character_at_a_time())
    };
    words.set_level(level);
    words
}

/// Install what a 自動認詞 worker found, or leave what is installed alone.
///
/// Its own function because the invariant is one a reader of the loop cannot
/// see: **a worker sends twice** — the answer, then the empty message
/// `Unlatch` posts as the thread ends — so this is called a second time, with
/// nothing, on the turn after every successful scan.
pub(crate) fn install_detected(
    editor: &mut yumete_core::Editor,
    found: &[yumete_core::discover::Found],
) {
    // Warning: **Nothing found, nothing touched** (#491). Every worker
    // sends **twice**: its answer, and then the empty one `Unlatch`
    // posts as the thread ends. The receiver takes one message per
    // turn, so the empty one landed on the turn *after* the answer —
    // and the clear below wiped the two hundred words that had just
    // gone in, one keystroke after they went in. 自動認詞 installed
    // nothing that outlived a single key, and 「宇夢」 in `yume.md`
    // never tinted however often it was scanned for.
    //
    // So the clear belongs **inside** the branch that has something to
    // put back, which is also the shape `discover_words` already uses.
    if !found.is_empty() {
        // Warning: **Forget the last scan before judging this one** (#466).
        // The filter below asks the segmenter in force 「do you already
        // join this?」 — and the segmenter in force **contains the
        // previous scan's own answer**. The worker has its own
        // dictionary and finds 阿寧 every time; the editor then threw it
        // away because run 1 had taught it, and `set_detected_words`
        // replaces rather than merges, so run 2 installed almost
        // nothing. The tint came and went on alternate saves.
        let had = editor.take_detected_words();
        let mut list = yumete_cjk::WordList::default();
        // The worker has already capped the list to a share of what it
        // read; everything it sends is meant to be used.
        for word in found.iter() {
            if !editor.joins_as_one(&word.word) {
                list.add(&word.word);
            }
        }
        // Warning: **A scan whose every word was already known is not an
        // answer either** (#466). `:word-discover` ends by *opening*
        // the listing it wrote, and opening a file asks for a scan —
        // of the listing, in `.yumete/`, where every word occurs once
        // and `MIN_COUNT` is five. So the command that had just
        // installed two hundred words watched them vanish on the next
        // keystroke. A scan that learns nothing must not unteach.
        editor.set_detected_words(match list.is_empty() {
            true => had,
            false => list,
        });
    }
}

/// Sends an empty answer when a 自動認詞 worker ends, however it ends.
///
/// The receiver clears `detecting` on anything it takes and installs nothing
/// for an empty list, so this costs one channel message and buys the guarantee
/// that a dead worker cannot switch the feature off for the session.
pub(crate) struct Unlatch(
    pub(crate) std::sync::mpsc::Sender<(Vec<yumete_core::discover::Found>, usize)>,
);

impl Drop for Unlatch {
    fn drop(&mut self) {
        let _ = self.0.send((Vec::new(), 0));
    }
}

/// How long before 自動認詞 scans a project again (#448).
///
/// 「其实我觉得 discover 可以过一段时间触发一次（不用太密集）」 — and a scan
/// answers a question that changes at the speed of writing, not of typing. Five
/// minutes of prose is a few hundred characters; the names in it were already
/// in the chapters the last scan read.
pub(crate) const DETECT_AGAIN: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// A `word<TAB>weight` list the reader wrote, from the first data directory
/// that has one.
fn read_word_list() -> Option<yumete_core::DictionarySegmenter> {
    for dir in yumete_config::data_search_dirs() {
        if let Ok(text) = std::fs::read_to_string(dir.join("segmentation.txt")) {
            return Some(yumete_core::DictionarySegmenter::from_text(&text, 0));
        }
    }
    None
}
