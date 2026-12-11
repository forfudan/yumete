//! **TeX formulas as pictures, by RaTeX**.
//!
//! Markdown writes its maths in TeX (`$…$`, `$$…$$`). The formula float
//! under the cursor ([`crate::maths`]) draws it here, and anything else that
//! shows a TeX formula set should too, so a formula looks the same
//! everywhere. Typst's own maths stays with the `typst` command
//! (`maths.rs`): it is a different language.
//!
//! [RaTeX](https://github.com/erweixin/RaTeX) (MIT) is KaTeX's layout in
//! Rust, with KaTeX's fonts (SIL OFL) built into the binary: no process, no
//! download, and a formula in well under a millisecond once warm, so it is
//! drawn where it is asked for.
//!
//! Two things it does that a terminal editor cannot have:
//!
//! - **It writes to standard error** (`ratex-unicode-font`) the first time it
//!   looks for a font for a character KaTeX's fonts lack — a 漢字 in
//!   `\text{}` — and standard error is the screen. Those two lookups are
//!   each made once a process, so `quietly` makes them itself, with
//!   standard error pointed at a file of its own, at the first formula that
//!   is not plain ASCII; whatever was said goes to `yumete.log`. From then on
//!   nothing in RaTeX writes there and no render touches standard error.
//!   Until then a render points it away too, in case a plain formula reaches
//!   for a font: **standard error is the whole process's**, and a command
//!   started while it points at the file would write into the file, so
//!   pointing it away and starting a command that shares it
//!   ([`stderr_steady`], `:!`) take one lock. Not at start-up: the two
//!   fonts are some eighty megabytes, and a session may draw no formula.
//! - **It may panic** on input it was not written for. A panic in it is
//!   caught ([`render`]) and said as the formula's error; the panic hook
//!   writes its message to the log instead of the screen, and the front
//!   end's leaves the screen alone for it ([`panicking_quietly`]).
//!
//! **The font for 漢字 in a formula** is RaTeX's own choice, and the only way
//! to make it is the `RATEX_UNICODE_FONT` variable: [`choose_cjk_font`] sets
//! it, once at start-up, to the CJK font the Typst formulas use
//! ([`CJK_FONTS`]), unless it is already set. On a Linux without any CJK
//! font, 漢字 in a formula come out as empty boxes.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use crate::maths::Picture;

/// Where systems keep a CJK font: the first one found is the one formulas
/// use, Typst's ([`crate::maths`]) and RaTeX's alike.
pub const CJK_FONTS: &[&str] = &[
    "/System/Library/Fonts/STHeiti Medium.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/Supplemental/Songti.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/wenquanyi/wqy-microhei/wqy-microhei.ttc",
    "C:\\Windows\\Fonts\\msyh.ttc",
    "C:\\Windows\\Fonts\\simsun.ttc",
];

/// The first CJK font in [`CJK_FONTS`] this system has.
pub fn cjk_font() -> Option<&'static str> {
    CJK_FONTS
        .iter()
        .copied()
        .find(|p| std::path::Path::new(p).is_file())
}

/// **Tell RaTeX which font to set 漢字 in**: the one the Typst formulas use,
/// unless `RATEX_UNICODE_FONT` already names one. Called once by `main`,
/// before any thread is started — changing the environment is safe only
/// then.
pub fn choose_cjk_font() {
    // The hook is wrapped here too, before any thread, so the front end's
    // own wraps it rather than racing it.
    hold_quiet_panics();
    if std::env::var_os("RATEX_UNICODE_FONT").is_some() {
        return;
    }
    if let Some(font) = cjk_font() {
        std::env::set_var("RATEX_UNICODE_FONT", font);
    }
}

thread_local! {
    static QUIET_PANIC: Cell<bool> = const { Cell::new(false) };
}

/// Whether the panic under way is one [`render`] catches: the front end's
/// panic hook leaves the screen as it is for it.
pub fn panicking_quietly() -> bool {
    QUIET_PANIC.with(Cell::get)
}

/// **`f` run with a panic in it caught as [`render`] catches RaTeX's**: the
/// screen left as it is and the panic in the log, for a thread that goes on
/// after it.
pub(crate) fn catch_quietly<T>(f: impl FnOnce() -> T) -> std::thread::Result<T> {
    QUIET_PANIC.with(|q| q.set(true));
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    QUIET_PANIC.with(|q| q.set(false));
    made
}

/// The colour ink is drawn in: red, green, blue.
pub type Ink = (u8, u8, u8);

/// **Draw `tex`** in `ink`, `size` pixels to the em, set on its own when
/// `display`: a PNG with a clear ground, or what was wrong with it. Never
/// panics, and writes nothing to the screen.
pub fn render(tex: &str, display: bool, ink: Ink, size: f32) -> Result<Picture, String> {
    render_on_baseline(tex, display, ink, size).map(|(picture, _)| picture)
}

/// **[`render`], and where the formula's baseline is**: pixels from the
/// picture's top, so a formula in a line of proportional type can sit on
/// the line's baseline (the rendered Markdown preview, `yumete-mdview`).
pub fn render_on_baseline(
    tex: &str,
    display: bool,
    ink: Ink,
    size: f32,
) -> Result<(Picture, f32), String> {
    let (size, padding) = (size.max(4.0), (size / 8.0).clamp(1.0, 4.0));
    let (png, [_, height, _]) = draw(tex, display, ink, size, padding, 1.0)?;
    let baseline = padding + height as f32 * size;
    let (width, height) =
        crate::graphics::png_size(&png).ok_or_else(|| "no picture came back".to_string())?;
    Ok((Picture { png, width, height }, baseline))
}

/// **A formula for `:export html`**: in `ink` on clear — black
/// for a printed page, the preview's writing for `:export-as-preview` — drawn at
/// three times a 40-pixel em so it stays sharp when printed, and measured in
/// `em` of the text around it — 1.1 of it, a little larger than the text as
/// KaTeX sets it (1.21), since a CJK line is already a full square tall.
/// Handed to the editor by `main` ([`yumete_core::Editor::set_formula_painter`]).
///
/// **`turned`**, for a formula down a vertical page: the
/// picture is turned a quarter turn clockwise in the bitmap, and measured as
/// it is then shown — as wide as it was tall and as tall as it was wide —
/// so the page shows an ordinary picture and turns nothing itself, which
/// every browser and reader app does alike.
pub fn for_export(
    tex: &str,
    display: bool,
    turned: bool,
    ink: [u8; 3],
) -> Result<yumete_core::export::Formula, String> {
    const SIZE: f32 = 40.0;
    const PAD: f32 = 1.0;
    const SCALE: f64 = 1.1;
    let (png, [width, height, depth]) =
        draw(tex, display, (ink[0], ink[1], ink[2]), SIZE, PAD, 3.0)?;
    let pad = f64::from(PAD / SIZE);
    let (width, height, depth) = (
        (width + 2.0 * pad) * SCALE,
        (height + depth + 2.0 * pad) * SCALE,
        (depth + pad) * SCALE,
    );
    Ok(match turned {
        false => yumete_core::export::Formula {
            png,
            width,
            height,
            depth,
        },
        true => yumete_core::export::Formula {
            png: turn_clockwise(&png)
                .ok_or_else(|| "the picture could not be turned".to_string())?,
            width: height,
            height: width,
            depth,
        },
    })
}

/// A PNG turned a quarter turn clockwise, as RGBA; `None` for bytes that are
/// not a PNG.
fn turn_clockwise(png: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).ok()?;
    let channels = match reader.output_color_type().0 {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let (w, h) = (frame.width as usize, frame.height as usize);
    let rgba = |x: usize, y: usize| -> [u8; 4] {
        let p = &buf[(y * w + x) * channels..][..channels];
        match channels {
            1 => [p[0], p[0], p[0], 255],
            2 => [p[0], p[0], p[0], p[1]],
            3 => [p[0], p[1], p[2], 255],
            _ => [p[0], p[1], p[2], p[3]],
        }
    };
    // Row `y` of the turned picture is column `y` of the upright one, read
    // from its foot up.
    let mut turned = Vec::with_capacity(w * h * 4);
    for y in 0..w {
        for x in 0..h {
            turned.extend_from_slice(&rgba(y, h - 1 - x));
        }
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, h as u32, w as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&turned).ok()?;
    }
    Some(out)
}

/// The PNG, and the formula's width and how far it reaches above and below
/// its baseline, in `em`; `padding` pixels of clear ground round it, all of
/// it `dpr` times.
fn draw(
    tex: &str,
    display: bool,
    ink: Ink,
    size: f32,
    padding: f32,
    dpr: f32,
) -> Result<(Vec<u8>, [f64; 3]), String> {
    use ratex_types::color::Color;
    use ratex_types::math_style::MathStyle;
    let tex = tex.trim();
    if tex.is_empty() {
        return Err("empty formula".to_string());
    }
    let colour = Color {
        r: ink.0 as f32 / 255.0,
        g: ink.1 as f32 / 255.0,
        b: ink.2 as f32 / 255.0,
        a: 1.0,
    };
    let style = if display {
        MathStyle::Display
    } else {
        MathStyle::Text
    };
    let options = ratex_render::RenderOptions {
        font_size: size,
        padding,
        background_color: Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        },
        font_dir: String::new(),
        device_pixel_ratio: dpr,
    };
    let made = quietly(tex, || {
        QUIET_PANIC.with(|q| q.set(true));
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let ast = ratex_parser::parser::parse(tex).map_err(|e| e.to_string())?;
            let layout = ratex_layout::LayoutOptions::default()
                .with_style(style)
                .with_color(colour);
            let laid = ratex_layout::layout(&ast, &layout);
            ratex_layout::validate_layout(&laid)?;
            let list = ratex_layout::to_display_list(&laid);
            ratex_render::render_to_png(&list, &options)
                .map(|png| (png, [list.width, list.height, list.depth]))
        }));
        QUIET_PANIC.with(|q| q.set(false));
        made
    });
    match made {
        Ok(result) => result.map_err(|e| tidy(&e)),
        Err(_) => Err("RaTeX could not lay this formula out".to_string()),
    }
}

/// RaTeX's message, without the type name it opens with.
fn tidy(said: &str) -> String {
    let said = said.lines().next().unwrap_or(said).trim();
    said.strip_prefix("ParseError: ")
        .or_else(|| said.strip_prefix("ParseError "))
        .unwrap_or(said)
        .trim()
        .to_string()
}

/// One lock for standard error while a render may point it away: two
/// renders would each put back the other's file, and a command started in
/// between would write into it.
static QUIET: Mutex<()> = Mutex::new(());

/// Whether RaTeX's two font lookups have been made, under [`quietly`]: from
/// then on it writes nothing to standard error.
static WARM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// **Standard error held as the process's own** while the guard lives: a
/// command that shares the editor's standard error is started under it, so
/// it never inherits the file a render points standard error at.
pub fn stderr_steady() -> std::sync::MutexGuard<'static, ()> {
    QUIET.lock().unwrap_or_else(|e| e.into_inner())
}

/// **Run `f`, the render of `tex`, with nothing reaching the screen.**
///
/// Once RaTeX has looked for its fonts, `f` just runs. Before, standard
/// error is pointed into a file of its own for it, under [`QUIET`], and put
/// back after, whatever was written there noted in the log; a `tex` that is
/// not plain ASCII is the one that has RaTeX's fonts looked for then, both
/// at once, after which no render needs to point it away.
fn quietly<T>(tex: &str, f: impl FnOnce() -> T) -> T {
    use std::sync::atomic::Ordering;
    hold_quiet_panics();
    if WARM.load(Ordering::Acquire) {
        return f();
    }
    let held = stderr_steady();
    if WARM.load(Ordering::Acquire) {
        drop(held);
        return f();
    }
    let Some(away) = Away::start() else {
        return f();
    };
    if !tex.is_ascii() {
        let _ = ratex_unicode_font::unicode_font_data_ref();
        let _ = ratex_unicode_font::fallback_font_data_ref();
        WARM.store(true, Ordering::Release);
    }
    let out = f();
    let said = away.finish();
    drop(held);
    if !said.trim().is_empty() {
        yumete_core::diag::note("formula", said.trim());
    }
    out
}

/// **A panic RaTeX's render catches is written to the log**, not to
/// standard error, which is the screen and, once RaTeX has its fonts, is
/// left where it is: the hook in force is wrapped once, and goes on for
/// every other panic.
fn hold_quiet_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| match panicking_quietly() {
            true => yumete_core::diag::note("formula", &info.to_string()),
            false => previous(info),
        }));
    });
}

/// Standard error, pointed away.
struct Away {
    file: std::fs::File,
    #[cfg(unix)]
    saved: libc::c_int,
    #[cfg(windows)]
    saved: windows_sys::Win32::Foundation::HANDLE,
    done: bool,
}

/// A file no one else can have opened: made new, in this user's temporary
/// folder, and taken off the disk as soon as it is open.
fn private_file() -> Option<std::fs::File> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("yumete-tex-{}-{n}.txt", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .ok()?;
    // Unlinked at once on Unix: the file lives on through the descriptor.
    #[cfg(unix)]
    let _ = std::fs::remove_file(&path);
    #[cfg(not(unix))]
    PENDING.with(|p| p.borrow_mut().push(path));
    Some(file)
}

#[cfg(not(unix))]
thread_local! {
    /// Files Windows will not let go of while open, removed once closed.
    static PENDING: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Away {
    #[cfg(unix)]
    fn start() -> Option<Away> {
        use std::io::Write;
        use std::os::unix::io::AsRawFd;
        let file = private_file()?;
        let _ = std::io::stderr().flush();
        // SAFETY: plain descriptor calls on descriptors this process owns;
        // each result is checked before it is used.
        unsafe {
            let saved = libc::dup(libc::STDERR_FILENO);
            if saved < 0 {
                return None;
            }
            if libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) < 0 {
                libc::close(saved);
                return None;
            }
            Some(Away {
                file,
                saved,
                done: false,
            })
        }
    }

    #[cfg(windows)]
    fn start() -> Option<Away> {
        use std::io::Write;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE};
        let file = private_file()?;
        let _ = std::io::stderr().flush();
        // SAFETY: the standard handle is read and replaced by a handle this
        // process owns, and put back when this is dropped.
        unsafe {
            let saved = GetStdHandle(STD_ERROR_HANDLE);
            if SetStdHandle(STD_ERROR_HANDLE, file.as_raw_handle() as _) == 0 {
                return None;
            }
            Some(Away {
                file,
                saved,
                done: false,
            })
        }
    }

    #[cfg(not(any(unix, windows)))]
    fn start() -> Option<Away> {
        None
    }

    /// Put standard error back.
    fn restore(&mut self) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        use std::io::Write;
        let _ = std::io::stderr().flush();
        #[cfg(unix)]
        // SAFETY: `saved` is the descriptor `start` duplicated.
        unsafe {
            libc::dup2(self.saved, libc::STDERR_FILENO);
            libc::close(self.saved);
        }
        #[cfg(windows)]
        // SAFETY: `saved` is the handle `start` read.
        unsafe {
            windows_sys::Win32::System::Console::SetStdHandle(
                windows_sys::Win32::System::Console::STD_ERROR_HANDLE,
                self.saved,
            );
        }
    }

    /// Put standard error back and read what was written.
    fn finish(mut self) -> String {
        use std::io::{Read, Seek};
        self.restore();
        let mut said = String::new();
        if self.file.seek(std::io::SeekFrom::Start(0)).is_ok() {
            let _ = (&self.file).take(64 * 1024).read_to_string(&mut said);
        }
        said
    }
}

impl Drop for Away {
    fn drop(&mut self) {
        self.restore();
        #[cfg(not(unix))]
        PENDING.with(|p| {
            for path in p.borrow_mut().drain(..) {
                let _ = std::fs::remove_file(path);
            }
        });
    }
}

/// **Formulas for the rendered Markdown preview**: RaTeX, as
/// the formula float draws them, with where each one's baseline is.
pub struct Ratex;

impl yumete_mdview::Formulas for Ratex {
    fn draw(
        &self,
        tex: &str,
        display: bool,
        ink: [u8; 3],
        size: f32,
    ) -> Result<yumete_mdview::Formula, String> {
        let (picture, baseline) = render_on_baseline(tex, display, (ink[0], ink[1], ink[2]), size)?;
        Ok(yumete_mdview::Formula {
            png: picture.png,
            baseline,
        })
    }
}

// ── Kept pictures ──────────────────────────────────────────────────────────

/// What a picture is a picture of: the formula, how it is set, its ink and
/// its size in tenths of a pixel to the em.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub tex: String,
    pub display: bool,
    pub ink: Ink,
    pub size: u32,
}

impl Key {
    /// The name the terminal's shelf knows the picture by.
    pub fn hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        ("tex", self).hash(&mut h);
        h.finish()
    }
}

/// How many formulas are kept drawn, and how many bytes of their pictures:
/// the float draws every version of the formula being typed, and one of a
/// sixty-row `aligned` is two megabytes of PNG, so a count alone would keep
/// a gigabyte.
const KEPT: usize = 512;
const KEPT_BYTES: usize = 32 << 20;

#[derive(Default)]
struct Shelf {
    made: HashMap<Key, Result<Arc<Picture>, String>>,
    order: VecDeque<Key>,
    /// What the kept pictures and their keys cost, in bytes.
    bytes: usize,
}

/// What keeping `made` under `key` costs.
fn cost(key: &Key, made: &Result<Arc<Picture>, String>) -> usize {
    key.tex.len() + made.as_ref().map_or_else(String::len, |p| p.png.len())
}

impl Shelf {
    /// Keep `made`, letting the oldest go until no more than [`KEPT`]
    /// formulas and [`KEPT_BYTES`] are kept; the newest is kept whatever it
    /// costs.
    fn keep(&mut self, key: &Key, made: &Result<Arc<Picture>, String>) {
        self.bytes += cost(key, made);
        match self.made.insert(key.clone(), made.clone()) {
            Some(old) => self.bytes -= cost(key, &old),
            None => self.order.push_back(key.clone()),
        }
        while self.order.len() > KEPT || (self.bytes > KEPT_BYTES && self.order.len() > 1) {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(gone) = self.made.remove(&old) {
                self.bytes -= cost(&old, &gone);
            }
        }
    }
}

static SHELF: Mutex<Option<Shelf>> = Mutex::new(None);

/// **The picture of `key`**, drawn now if it is not kept already.
pub fn picture(key: &Key) -> Result<Arc<Picture>, String> {
    {
        let shelf = SHELF.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(made) = shelf.as_ref().and_then(|s| s.made.get(key)) {
            return made.clone();
        }
    }
    let made = render(&key.tex, key.display, key.ink, key.size as f32 / 10.0).map(Arc::new);
    let mut shelf = SHELF.lock().unwrap_or_else(|e| e.into_inner());
    shelf.get_or_insert_with(Shelf::default).keep(key, &made);
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Ink = (0x20, 0x20, 0x20);

    #[test]
    fn a_formula_comes_back_as_a_picture() {
        let inline = render(r"x^2", false, INK, 20.0).expect("x^2");
        let display =
            render(r"\sum_{k=1}^{n} k = \frac{n(n+1)}{2}", true, INK, 20.0).expect("a sum");
        assert!(
            inline.width > 5 && inline.height > 5,
            "{}×{}",
            inline.width,
            inline.height
        );
        assert!(
            display.height > inline.height,
            "set on its own it is taller"
        );
        assert_eq!(
            crate::graphics::png_size(&display.png),
            Some((display.width, display.height))
        );
        // Bigger type, a bigger picture.
        let big = render(r"x^2", false, INK, 40.0).unwrap();
        assert!(big.width > inline.width && big.height > inline.height);
    }

    /// **The baseline comes back with the picture**: inside it, below the
    /// middle of a formula that only rises (`x^2`), above the bottom of one
    /// that also descends (`y_1`).
    #[test]
    fn a_formula_says_where_its_baseline_is() {
        let (up, base_up) = render_on_baseline(r"x^2", false, INK, 20.0).unwrap();
        assert!(
            base_up > up.height as f32 / 2.0 && base_up <= up.height as f32,
            "{base_up} in {}",
            up.height
        );
        let (down, base_down) = render_on_baseline(r"y_1", false, INK, 20.0).unwrap();
        assert!(
            base_down < down.height as f32 - 2.0,
            "{base_down} in {}",
            down.height
        );
    }

    /// **A formula for an HTML export** is measured in `em` of
    /// the text: about a line tall for `x^2`, reaching below the baseline
    /// for a fraction, and drawn three times finer than it is shown.
    #[test]
    fn a_formula_for_a_page_is_measured_in_em() {
        let x = for_export(r"x^2", false, false, [0, 0, 0]).expect("x^2");
        assert!(x.height > 0.8 && x.height < 1.6, "{}", x.height);
        assert!(x.depth >= 0.0 && x.depth < x.height, "{}", x.depth);
        let (_, tall) = crate::graphics::png_size(&x.png).expect("a PNG");
        // 1.1 of an em of text is one em of the 40-pixel drawing, three times.
        let shown = x.height / 1.1 * 40.0 * 3.0;
        assert!(
            (f64::from(tall) - shown).abs() <= 2.0,
            "{tall} pixels for {shown}"
        );
        let frac = for_export(r"\frac{a}{b}", true, false, [0, 0, 0]).unwrap();
        assert!(frac.height > x.height && frac.depth > x.depth);
        assert!(for_export(r"\frac{a", false, false, [0, 0, 0]).is_err());
    }

    /// **A formula turned for a vertical page** is turned in
    /// the bitmap, clockwise: the picture as tall as the upright one is wide,
    /// and what was its top row its right-hand column.
    #[test]
    fn a_formula_for_a_vertical_page_is_turned_in_the_bitmap() {
        let up = for_export(r"x^2+y^2", false, false, [0, 0, 0]).unwrap();
        let down = for_export(r"x^2+y^2", false, true, [0, 0, 0]).unwrap();
        assert_eq!((down.width, down.height), (up.height, up.width));
        let (w, h) = crate::graphics::png_size(&up.png).unwrap();
        assert_eq!(crate::graphics::png_size(&down.png), Some((h, w)));
        // Two pixels, red over blue, become blue beside red.
        let mut made = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut made, 1, 2);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[255, 0, 0, 0, 0, 255])
                .unwrap();
        }
        let turned = turn_clockwise(&made).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&turned))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut buf).unwrap();
        assert_eq!((frame.width, frame.height), (2, 1));
        assert_eq!(&buf[..8], &[0, 0, 255, 255, 255, 0, 0, 255]);
    }

    /// **A broken formula is said, never a panic**: an unknown command, an
    /// argument never closed, an empty one.
    #[test]
    fn a_broken_formula_says_what_is_wrong() {
        for tex in [
            r"\nosuchcommand{x}",
            r"\frac{a}{",
            "",
            "   ",
            r"\begin{matrix} a",
            "}}}",
        ] {
            match render(tex, true, INK, 20.0) {
                Err(why) => assert!(!why.is_empty(), "{tex:?}"),
                Ok(_) => panic!("{tex:?} drew"),
            }
        }
        assert!(tidy("ParseError: Undefined control sequence: \\foo")
            .starts_with("Undefined control sequence"));
    }

    /// **The shelf keeps to a budget in bytes as well as in formulas**: big
    /// pictures let the oldest go well before 512 are kept, small ones up to
    /// 512, and the newest stays however big it is.
    #[test]
    fn the_shelf_keeps_to_a_budget_in_bytes() {
        let key = |n: usize| Key {
            tex: format!("x_{{{n}}}"),
            display: true,
            ink: INK,
            size: 200,
        };
        let pic = |bytes: usize| {
            Ok(Arc::new(Picture {
                png: vec![0; bytes],
                width: 1,
                height: 1,
            }))
        };
        let mut shelf = Shelf::default();
        for n in 0..600 {
            shelf.keep(&key(n), &pic(2 << 20));
            assert!(shelf.bytes <= KEPT_BYTES, "{n}: {}", shelf.bytes);
        }
        assert_eq!(shelf.made.len(), shelf.order.len());
        assert!(
            shelf.made.len() < 20 && shelf.made.contains_key(&key(599)),
            "{}",
            shelf.made.len()
        );
        let mut shelf = Shelf::default();
        for n in 0..600 {
            shelf.keep(&key(n), &pic(100));
        }
        assert_eq!(shelf.made.len(), KEPT);
        shelf.keep(&key(1000), &pic(KEPT_BYTES * 2));
        assert_eq!(shelf.made.len(), 1, "the newest, alone");
        // Drawn again, a formula costs what it costs now, once.
        shelf.keep(&key(1000), &pic(10));
        assert_eq!(shelf.bytes, cost(&key(1000), &pic(10)));
    }

    #[test]
    fn a_drawn_formula_is_kept() {
        let key = Key {
            tex: r"\alpha+\beta".to_string(),
            display: false,
            ink: INK,
            size: 200,
        };
        let first = picture(&key).unwrap();
        let again = picture(&key).unwrap();
        assert!(Arc::ptr_eq(&first, &again), "drawn once");
        assert_ne!(
            key.hash(),
            Key {
                size: 210,
                ..key.clone()
            }
            .hash()
        );
    }

    /// **Once RaTeX has looked for its fonts no render touches standard
    /// error**, which is the whole process's: a command started meanwhile
    /// on another thread would inherit whatever it pointed at.
    #[cfg(unix)]
    #[test]
    fn after_the_fonts_a_render_leaves_standard_error_alone() {
        let _ = render(r"\text{面积} = \pi r^2", true, INK, 24.0);
        let stat = || {
            // SAFETY: `fstat` on descriptor 2 into a zeroed struct.
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            assert_eq!(unsafe { libc::fstat(libc::STDERR_FILENO, &mut st) }, 0);
            (st.st_dev, st.st_ino)
        };
        let own = stat();
        let drawing = std::thread::spawn(|| {
            for n in 0..200 {
                let _ = render(&format!(r"x^{{{n}}} + \frac{{a}}{{{n}}}"), false, INK, 20.0);
            }
        });
        let mut looked = 0;
        while !drawing.is_finished() {
            assert_eq!(
                stat(),
                own,
                "standard error pointed away after {looked} looks"
            );
            looked += 1;
        }
        drawing.join().unwrap();
    }

    /// **Nothing reaches the screen**: RaTeX says which font it
    /// found for a 漢字 on standard error, and standard error is the
    /// terminal. Run in a process of its own, with nothing capturing its
    /// output, and its standard error read back.
    #[test]
    fn a_formula_writes_nothing_to_standard_error() {
        if std::env::var_os("YUMETE_TEX_STDERR_CHILD").is_some() {
            let _ = render(r"\text{面积} = \pi r^2", true, INK, 24.0);
            let _ = render(r"\text{한국어とかな}", false, INK, 24.0);
            let _ = render(r"\broken{", false, INK, 24.0);
            return;
        }
        let me = std::env::current_exe().unwrap();
        let out = std::process::Command::new(me)
            .args([
                "--exact",
                "tex::tests::a_formula_writes_nothing_to_standard_error",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("YUMETE_TEX_STDERR_CHILD", "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "the child failed: {said}");
        assert!(!said.contains("ratex"), "standard error got: {said}");
        assert!(said.trim().is_empty(), "standard error got: {said}");
    }
}
