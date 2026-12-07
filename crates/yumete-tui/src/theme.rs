//! 【墨香】 — one theme, computed, and everywhere (Feature #152).
//!
//! Every colour the editor draws comes from here, and here is **four inks**:
//!
//! - **黑墨** — the ground the page is written on.
//! - **白金墨** — the writing. A white with a little gold in it, not a bone:
//!   over a whole screen a bone ink turns every grey on the ladder warm, and
//!   then the prose, the headings and the furniture are one colour and the
//!   page has no ranks in it.
//! - **金墨** — what is **not** prose: a heading, a table's header row, the
//!   name beside a value. Worth finding precisely because the rest is grey.
//! - **紅墨** — what is **wrong**: a torn row, a component with no row, a
//!   footnote's mark. Never emphasis.
//!
//! Everything between the first two is a rung on a ladder ([`Ladder::step`]);
//! 金 and 紅 are not quantities of ink and so cannot be on it.
//!
//! Before this, the two anchors dressed the candidate panel, the sidebar, the
//! tab bar, the `:` menu and the detail panel — and the manuscript itself was
//! drawn with no colour at all, in the terminal's own ink on the terminal's own
//! ground. Every other tint in the program was a hand-picked RGB triple in one
//! of four files, measured against a ground the editor did not control. Two of
//! them measured 1.00:1 and 1.11:1 against what they were drawn on: a rule
//! painted in exactly its own background, and a 稿紙 tick that has never been
//! seen.
//!
//! ## Where things sit
//!
//! The rungs are not evenly useful and [`rung`] says why: below 350 a colour is
//! ink you can read, above 730 it is a ground you can write on, and the third
//! of the ladder between the two carries nothing except a rule, which is
//! neither. Anything placed there by eye — and several things were — comes out
//! too faint to read and too pale to write on.

/// 三個字節的顏色——OSC 10/11/12 要的就是這三個數，不是一個 `Color`。
///
/// 兩支取色的函數（[`Palette::caret`]、[`Palette::paper_bytes`]）交的都是它；
/// 這件事的解釋掛在這個名字上。
pub type Rgb = (u8, u8, u8);

use ratatui::style::{Color, Modifier, Style};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::RwLock;
use yumete_config::{rung, Config, Ground, Ladder, Mode, ThemeConfig};
use yumete_core::say;

/// The theme `:theme` picked, if it picked one.
///
/// The config's own theme is what the editor starts in; this is the one a
/// reader named while it was running, and it outranks it for as long as the
/// session lasts. Not written back to the config file — that is for what you
/// want every day.
static CHOSEN: RwLock<Option<ThemeConfig>> = RwLock::new(None);

/// What the theme in force is called.
pub fn name(config: &Config) -> String {
    in_force(config).name
}

/// Whether the theme in force has no light half.
pub fn dark_only(config: &Config) -> bool {
    in_force(config).dark_only
}

/// Wear this theme from now on.
/// **眼下選着的那一個，原樣取一份**（預覽用）。
///
/// `None` ＝ 誰都沒選過，配置裏那一個還在位子上——放回去的時候也放回 `None`。
pub fn snapshot() -> Option<ThemeConfig> {
    CHOSEN.read().ok().and_then(|c| c.clone())
}

/// 把 [`snapshot`] 取的那一份放回去。
pub fn put_back(was: Option<ThemeConfig>) {
    if let Ok(mut chosen) = CHOSEN.write() {
        *chosen = was;
    }
}

pub fn choose(theme: ThemeConfig) {
    if let Ok(mut chosen) = CHOSEN.write() {
        *chosen = Some(theme);
    }
}

/// The theme in force: the one `:theme` named, else the config's.
fn in_force(config: &Config) -> ThemeConfig {
    let mut theme = match CHOSEN.read().ok().and_then(|c| c.clone()) {
        Some(theme) => theme,
        None => config.theme.clone(),
    };
    if let Some(fill) = FILL.load(Ordering::Relaxed).checked_sub(1) {
        theme.fill = fill == 1;
    }
    theme
}

/// What `:theme-fill` last said: `0` nothing, `1` off, `2` on.
///
/// Carried beside the theme rather than in it, so that changing the theme does
/// not silently undo the answer — 「代碼要不要坐在框裏」 is a habit of the
/// reader's, not a property of 墨香.
static FILL: AtomicU8 = AtomicU8::new(0);

/// Whether a coloured run gets a ground now, for the `:` panel to say.
pub fn fill_in_force(config: &Config) -> bool {
    in_force(config).fill
}

/// Say whether a coloured run gets a ground, and answer what is in force now.
///
/// `:theme-fill` on its own flips it, as every switch does.
pub fn set_fill(how: yumete_core::command::Switch, config: &Config) -> bool {
    let now = in_force(config).fill;
    let want = how.over(now);
    FILL.store(1 + u8::from(want), Ordering::Relaxed);
    want
}

/// Which mood is in force, once the terminal has been asked.
///
/// A global, like the language: it is settled at startup and again when the
/// terminal answers differently ([`ask_again`]), and every part of the drawing
/// needs it without having anywhere to have been handed it.
static MOOD: AtomicU8 = AtomicU8::new(0);

/// What the terminal said when it was asked, so `system` can be gone back to.
///
/// Asked at start-up and again each time the window comes back to the front
/// ([`ask_again`], which keeps the key reader off the terminal while the
/// answer is read). `0` is「沒問到」.
static ANSWERED: AtomicU8 = AtomicU8::new(0);

/// Whether the terminal, asked again from inside the loop, said nothing.
static SILENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Remember what the terminal turned out to be.
pub fn set_dark(dark: bool) {
    MOOD.store(u8::from(dark), Ordering::Relaxed);
}

/// Whether the mood was chosen out loud (`:theme-mode`), rather than settled
/// from the config or the terminal.
static CHOSEN_MOOD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// **Whether anybody has settled the mood yet** — the guard behind
/// [`Palette::of`]'s test-only assertion.
///
/// `MOOD` starts at 0, which reads as「light」and is indistinguishable from a
/// light mood somebody settled on purpose. That is what made §5.12.58 cost
/// seventeen days: a test took its palette before its first frame, got the
/// unsettled light one, and compared it against a frame drawn dark — no error,
/// just two colours that did not match, and a failure message about grounds.
static SETTLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Say the mood **and remember that it was asked for**, so nothing settles over
/// it afterwards. What `:theme-mode` calls; `settle` is what start-up calls.
pub fn choose_mood(dark: bool) {
    CHOSE_SYSTEM.store(false, Ordering::Relaxed);
    CHOSEN_MOOD.store(true, Ordering::Relaxed);
    SETTLED.store(true, Ordering::Relaxed);
    set_dark(dark);
}

/// `:theme-mode system` was the choice: the mood follows the terminal.
static CHOSE_SYSTEM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `:theme-mode system`: the terminal's answer now, and **the choice kept as
/// 「system」**: keeping `dark` from a session ended in a dark terminal would
/// force it on a light one.
pub fn choose_the_terminals_mood(dark: bool) {
    choose_mood(dark);
    CHOSE_SYSTEM.store(true, Ordering::Relaxed);
}

/// The mood `:theme-mode` chose, if it chose one, as that command spells it.
pub fn chosen_mood() -> Option<&'static str> {
    if !CHOSEN_MOOD.load(Ordering::Relaxed) {
        return None;
    }
    Some(match (CHOSE_SYSTEM.load(Ordering::Relaxed), dark()) {
        (true, _) => "system",
        (false, true) => "dark",
        (false, false) => "light",
    })
}

/// What `:theme-fill` said, if it said anything.
pub fn chosen_fill() -> Option<bool> {
    FILL.load(Ordering::Relaxed)
        .checked_sub(1)
        .map(|fill| fill == 1)
}

/// **Forget what `:theme`, `:theme-mode` and `:theme-fill` chose**, so the
/// config's answers are in force again. `:reload-config` is the way back to
/// the saved settings, so it must not leave a chosen theme on.
pub fn forget_choices() {
    put_back(None);
    FILL.store(0, Ordering::Relaxed);
    CHOSEN_MOOD.store(false, Ordering::Relaxed);
    CHOSE_SYSTEM.store(false, Ordering::Relaxed);
}

/// Whether the page is dark.
pub fn dark() -> bool {
    MOOD.load(Ordering::Relaxed) == 1
}

/// Settle the mood from the config and, when it says `auto`, from the terminal.
///
/// `auto` asks the **terminal**, not the operating system, and that is the
/// right question: a dark terminal on a light desktop wants a dark editor, and
/// the reader who set it that way has already answered.
pub fn settle(config: &Config, terminal_is_dark: Option<bool>) {
    // Warning: **A mood somebody asked for out loud is not re-settled** (#470).
    // `frame_to` settles before every offscreen frame, which is right for the
    // ordinary case and wrong the moment `--keys=':theme-mode light'` has
    // already answered: the config's `mode` would be applied straight over the
    // reader's own word, and the picture would show the theme they did not
    // ask for.
    if CHOSEN_MOOD.load(Ordering::Relaxed) {
        return;
    }
    SETTLED.store(true, Ordering::Relaxed);
    ANSWERED.store(
        match terminal_is_dark {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        },
        Ordering::Relaxed,
    );
    set_dark(match config.theme.mode {
        Mode::Dark => true,
        Mode::Light => false,
        // No answer from the terminal means an old one, and an old terminal is
        // far likelier to be dark than light.
        Mode::Auto => terminal_is_dark.unwrap_or(true),
    });
}

/// Settle the mood, asking the terminal only if the config has not decided.
///
/// The one call the editor makes at start-up. A reader who wrote `mode =
/// "dark"` is not asked anything, and neither is their terminal — the question
/// costs a round trip and the answer would be thrown away.
pub fn settle_at_startup(config: &Config) {
    let asked = match config.theme.mode {
        Mode::Auto => ask_the_terminal(),
        _ => None,
    };
    settle(config, asked);
}

/// What the terminal answered when it was last asked, if it answered.
pub fn terminal_answer() -> Option<bool> {
    match ANSWERED.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// **Ask the terminal again when its window comes back to the front**, and
/// follow it if its ground went light or dark meanwhile. Whether the mood
/// changed is the answer, so the caller knows to draw.
///
/// The window coming back is when a switch is seen: the terminal was put in
/// the other mood while the reader was elsewhere, or the whole desktop was.
/// A switch made while the window stays in front waits for the next return.
///
/// Only a mood that follows the terminal is asked about: `mode = "auto"`
/// with nothing chosen over it, or `:theme-mode system`. The key reader is
/// kept off the terminal while the answer is read, or it would take the
/// reply as a run of keys; a terminal that does not answer leaves the mood
/// as it was.
///
/// Warning: **The page's own paper is taken off the terminal first** (OSC
/// 111). The loop tells the terminal the page's paper as its ground, and a
/// terminal asked for its ground then answers with that, which is the mood
/// already in force and never the one it was switched to. The caller says
/// the paper again afterwards.
///
/// Warning: **A terminal that once says nothing is not asked again.** Each
/// ask would cost its whole wait at every return to the window, and a reply
/// that comes after the wait is read as keys.
#[cfg(unix)]
pub(crate) fn ask_again(config: &Config) -> bool {
    use std::io::Write as _;
    let follows = match CHOSEN_MOOD.load(Ordering::Relaxed) {
        true => CHOSE_SYSTEM.load(Ordering::Relaxed),
        false => matches!(config.theme.mode, Mode::Auto),
    };
    if !follows || SILENT.load(Ordering::Relaxed) {
        return false;
    }
    let was = dark();
    crate::pause_the_reader();
    let mut out = std::io::stdout();
    let _ = out.write_all(b"\x1b]111\x07");
    let _ = out.flush();
    let asked = ask_the_terminal();
    crate::resume_the_reader();
    let Some(now) = asked else {
        SILENT.store(true, Ordering::Relaxed);
        return false;
    };
    ANSWERED.store(if now { 1 } else { 2 }, Ordering::Relaxed);
    set_dark(now);
    now != was
}

#[cfg(not(unix))]
pub(crate) fn ask_again(_config: &Config) -> bool {
    false
}

/// Ask the terminal what colour its ground is (OSC 11).
///
/// `mode = "auto"` has to be answered before the first frame, and the terminal
/// is the one that knows: it is asked `\x1b]11;?` and replies with its own
/// background as `rgb:RRRR/GGGG/BBBB`. This is a better question than the
/// desktop's appearance setting, which is what "follows the system" usually
/// means — a reader with a dark terminal on a light desktop has already said
/// which they want, and their terminal is the thing whose ground the editor is
/// about to paint over.
///
/// Terminals that do not answer are left to the config's own fallback, and an
/// unanswering one costs a tenth of a second at start-up.
///
/// Warning: The reply is read **straight off the descriptor**, which takes whatever
/// is in it — the terminal's answer *and anything the reader has already
/// typed*. Dropping that loses the first tenth of a second of the session:
/// `yumete 第三章.md` followed straight away by `iHELLO` would leave the file
/// untouched. What is not part of the reply goes to
/// [`crate::typed_ahead`], which the front end plays back before it enters the
/// loop.
#[cfg(unix)]
pub fn ask_the_terminal() -> Option<bool> {
    crate::typed_ahead::ask(b"\x1b]11;?\x1b\\", b"", |reply| {
        ground_is_dark(reply).map(|dark| (dark, osc_span(reply)))
    })
}

#[cfg(not(unix))]
pub fn ask_the_terminal() -> Option<bool> {
    None
}

/// Where the `\x1b]11;…rgb:…` answer sits inside everything that was read.
///
/// Everything outside it was typed by a person — see [`crate::typed_ahead`].
/// An answer with no terminator yet runs to the end of what has arrived.
#[cfg(unix)]
fn osc_span(reply: &[u8]) -> std::ops::Range<usize> {
    let Some(rgb) = find(reply, b"rgb:") else {
        return 0..0;
    };
    // Back to the `\x1b]` that introduced it, and forward to `\x1b\` or BEL.
    let start = reply[..rgb]
        .windows(2)
        .rposition(|w| w == b"\x1b]")
        .unwrap_or(rgb);
    let tail = &reply[rgb..];
    let end = tail
        .iter()
        .position(|&b| b == 0x07)
        .map(|i| rgb + i + 1)
        .or_else(|| find(tail, b"\x1b\\").map(|i| rgb + i + 2))
        .unwrap_or(reply.len());
    start..end
}

/// The first index at which `needle` appears in `hay`.
///
/// Gated like [`osc_span`], and for the same reason: only the unix probe
/// reads a reply, so elsewhere this is dead code rather than a warning.
#[cfg(unix)]
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Read `…rgb:RRRR/GGGG/BBBB…` out of a terminal's reply, and weigh it.
///
/// The components are hexadecimal and may be one to four digits wide, which is
/// a scale and not a number: `f` and `ffff` are both full. Each is read as a
/// fraction of its own width.
///
/// Only the probe above calls it, and the probe is the unix one — so on a
/// platform without it this parser is dead code rather than a warning.
#[cfg(unix)]
fn ground_is_dark(reply: &[u8]) -> Option<bool> {
    let text = std::str::from_utf8(reply).ok()?;
    let rest = text.split("rgb:").nth(1)?;
    let mut parts = rest.split('/');
    let mut channel = || -> Option<f64> {
        let digits: String = parts
            .next()?
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        if digits.is_empty() {
            return None;
        }
        let full = 16f64.powi(digits.len() as i32) - 1.0;
        Some(u32::from_str_radix(&digits, 16).ok()? as f64 / full)
    };
    let (r, g, b) = (channel()?, channel()?, channel()?);
    // The reply is not complete until the third component has all its digits,
    // and a `/` after it — or a terminator — is what says so.
    if !rest
        .split('/')
        .nth(2)?
        .chars()
        .any(|c| !c.is_ascii_hexdigit())
    {
        return None;
    }
    let light = |v: f64| match v <= 0.04045 {
        true => v / 12.92,
        false => ((v + 0.055) / 1.055).powf(2.4),
    };
    // Halfway up in *perceived* lightness (L\* 50), not halfway up the numbers:
    // a mid grey looks light long before its luminance reaches a half.
    Some(0.2126 * light(r) + 0.7152 * light(g) + 0.0722 * light(b) < 0.1833)
}

/// Every colour, from three numbers.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    ladder: Ladder,
    mark: (u8, u8, u8),
    gold: (u8, u8, u8),
    /// 官服品色 — 紫（一三品）、綠（六七品）、藍（八九品）, for the things on
    /// the page that are **not prose**: a literal, a quotation, an address.
    purple: (u8, u8, u8),
    green: (u8, u8, u8),
    azure: (u8, u8, u8),
    amber: (u8, u8, u8),
    /// 變調 — 橙、粉、青、黃綠.
    orange: (u8, u8, u8),
    pink: (u8, u8, u8),
    cyan: (u8, u8, u8),
    lime: (u8, u8, u8),
    /// Whether a coloured run also gets a ground (`:theme-fill`).
    fill: bool,
    /// Colours copied from a borrowed theme, which win over the ones worked
    /// out here (see [`yumete_config::Pinned`]).
    pinned: Option<yumete_config::Pinned>,
    /// Hues for bold, italic, heading levels and list markers.
    prose: Option<yumete_config::Prose>,
    paint: bool,
    /// Whether this is the work area that is only being *read* (Feature #176).
    ///
    /// Everything in it steps one rung back toward the page — the writing, the
    /// furniture, 金 and 朱 alike — so which half the keys are in is answered
    /// by *weight*, at a glance, without a second colour and without painting
    /// the two halves different grounds. It is what tmux does to an inactive
    /// pane and what a printed page does to a facing note: the thing you are
    /// not reading is not louder, it is quieter.
    ///
    /// How far, per thousand of the way to the page: 0 for the window the
    /// keys are in. Set from `[theme] inactive` and `[theme] focus`, two
    /// settings because one share is too much for a window and too little for
    /// focus mode.
    faded: u32,
    /// What [`Self::faded`] stands a window back by, and what
    /// [`Self::stood_back`] stands a paragraph back by in focus mode.
    inactive: u32,
    focus: u32,
}

/// One of the colours that is **not** a quantity of ink — 金, 朱, and the three
/// 官服品色 — named so a ground can be asked for by which one it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    /// 龍袍.
    Gold,
    /// 朱 — 這裏不對.
    Mark,
    /// 一至三品.
    Purple,
    /// 六至七品.
    Green,
    /// 八至九品.
    Azure,
    /// 皇室 — under 龍袍's 金.
    Amber,
}

/// A colour as hue (degrees), lightness and saturation (both per cent).
fn to_hsl((r, g, b): (u8, u8, u8)) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let light = (max + min) / 2.0;
    let span = max - min;
    if span.abs() < f64::EPSILON {
        return (0.0, light * 100.0, 0.0);
    }
    let sat = match light > 0.5 {
        true => span / (2.0 - max - min),
        false => span / (max + min),
    };
    let hue = if max == r {
        ((g - b) / span) % 6.0
    } else if max == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    ((hue * 60.0).rem_euclid(360.0), light * 100.0, sat * 100.0)
}

/// The colour that hue, lightness and saturation name.
fn from_hsl(hue: f64, light: f64, sat: f64) -> Color {
    let (light, sat) = (light / 100.0, sat / 100.0);
    if sat.abs() < f64::EPSILON {
        let v = (light * 255.0).round().clamp(0.0, 255.0) as u8;
        return Color::Rgb(v, v, v);
    }
    let q = match light < 0.5 {
        true => light * (1.0 + sat),
        false => light + sat - light * sat,
    };
    let p = 2.0 * light - q;
    let channel = |mut t: f64| -> u8 {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    let h = hue / 360.0;
    Color::Rgb(channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
}

/// Relative luminance (WCAG), for the palette's own contrast questions.
fn luminance(c: Color) -> f64 {
    let Color::Rgb(r, g, b) = c else {
        panic!("not an rgb colour")
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// One channel, out of what the terminal is handed and into **light** — the
/// space colours may be added in (#508).
fn linear(v: u8) -> f64 {
    let v = f64::from(v) / 255.0;
    match v <= 0.03928 {
        true => v / 12.92,
        false => ((v + 0.055) / 1.055).powf(2.4),
    }
}

/// How much colour a 分詞 `color` mark carries, as CIELAB chroma distance
/// (Δab), for an ink of this `lightness` (#510).
///
/// Warning: **It depends on the ink, and it has to.** Equal measured chroma is not
/// equal *visibility*: the eye tells hues apart worse the darker they get, and
/// a light page's ink sits at L\* 17 where 「light 模式下墨色都是黑色的」 —
/// 10.8, which reads clearly against the dark page's L\* 83 ink, was invisible
/// there. The two ends were picked by eye, a straight line
/// between them.
///
/// Warning: It is **not** that the dark ink has no room: the walk lowers red as well
/// as raising blue, and red carries little luminance, so 19.5 on the light page
/// costs 1.047:1 of brightness — against the 1.38:1 that made `ink` read as
/// emphasis in the first place.
fn word_hue_chroma(lightness: f64) -> f64 {
    // L* 82.8 → 10.8, L* 16.6 → 19.5.
    (21.7 - 0.1314 * lightness).clamp(8.0, 26.0)
}

/// CIELAB, for asking how far apart two colours *look* rather than how far
/// apart their bytes are (#510). D65, the sRGB white.
fn lab((r, g, b): (u8, u8, u8)) -> (f64, f64, f64) {
    let (rl, gl, bl) = (linear(r), linear(g), linear(b));
    let x = (0.4124 * rl + 0.3576 * gl + 0.1805 * bl) / 0.95047;
    let y = 0.2126 * rl + 0.7152 * gl + 0.0722 * bl;
    let z = (0.0193 * rl + 0.1192 * gl + 0.9505 * bl) / 1.08883;
    let f = |t: f64| match t > 0.008_856 {
        true => t.cbrt(),
        false => 7.787 * t + 16.0 / 116.0,
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

/// **How far apart two colours look**: the distance between them in
/// CIELAB (ΔE 1976), about 2.3 at the least the eye can tell.
#[cfg(test)]
pub(crate) fn apart(a: Color, b: Color) -> f64 {
    let (Color::Rgb(r, g, bl), Color::Rgb(r2, g2, b2)) = (a, b) else {
        panic!("not an rgb colour")
    };
    let (p, q) = (lab((r, g, bl)), lab((r2, g2, b2)));
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2) + (p.2 - q.2).powi(2)).sqrt()
}

/// And back. Out of range is clamped: a walk through light can leave the cube.
fn srgb(v: f64) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = match v <= 0.003_130_8 {
        true => v * 12.92,
        false => 1.055 * v.powf(1.0 / 2.4) - 0.055,
    };
    (v * 255.0).round() as u8
}

/// **`b` mixed into `a`, `share` percent of it**, in light ([`linear`]):
/// half and half is half the light of each. A colour the terminal names
/// rather than gives keeps `a`.
pub(crate) fn mixed(a: Color, b: Color, share: u8) -> Color {
    let (Color::Rgb(r, g, bl), Color::Rgb(r2, g2, b2)) = (a, b) else {
        return a;
    };
    let k = f64::from(share.min(100)) / 100.0;
    let mix = |x: u8, y: u8| srgb(linear(x) + (linear(y) - linear(x)) * k);
    Color::Rgb(mix(r, r2), mix(g, g2), mix(bl, b2))
}

/// The WCAG contrast ratio between two colours.
pub(crate) fn contrast(a: Color, b: Color) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// How far back a 分詞 `line` sits from the writing (#501).
///
/// 第 50 檔. It went 35 → 70 → 50: 35 was 「不够淡」, and 70 — picked off a
/// picture of the five candidates — turned out to disappear in use, because
/// the rule sits **hard against the bottom half of the characters** rather
/// than in clear space: 「他紧挨着字的下半部分，7000 看不出来」. A swatch and a
/// page of prose are not the same test.
const RULE_BACK: u16 = 5000;

impl Palette {
    /// The palette in force.
    pub fn of(config: &Config) -> Palette {
        // Warning: **Asking for the palette before anybody settled the mood is a
        // bug, and a silent one** (§5.12.58). `MOOD` starts at 0 — which reads
        // as「light」 — so the answer looks perfectly ordinary and is simply
        // the wrong theme. Every drawing path settles first (`run` at startup,
        // `frame_to` per shot, the test helpers per frame); a caller that does
        // not is asking a question it has not set up.
        //
        // Test builds only: in production `run` settles before the first frame
        // and a panic here would be a crash where the old behaviour was a
        // wrong colour. In a test it is the difference between seventeen days
        // and one line.
        #[cfg(test)]
        assert!(
            SETTLED.load(Ordering::Relaxed),
            "Palette::of before the mood was settled — call the test's `ink()` \
             helper (it settles), or `Palette::in_mood` to say which mood you \
             mean. Reading the palette before the first frame gets the light \
             one and the frame comes out dark. 見 development.md §5.12.58."
        );
        // The two fades are the reader's, not the theme's: `:theme` swaps the
        // theme and must not swap them.
        Palette {
            inactive: fade_of(config.theme.inactive),
            focus: fade_of(config.theme.focus),
            ..Palette::of_theme(&in_force(config), dark())
        }
    }

    /// The palette a config would give in the stated mood.
    ///
    /// The mood is a global because everything that draws needs it and nothing
    /// that draws is handed it; this is the way in that does not consult it,
    /// which is what lets a test say what it means.
    pub fn in_mood(config: &Config, dark: bool) -> Palette {
        Palette::of_theme(&config.theme, dark)
    }

    /// One theme, in one mood.
    pub fn of_theme(theme: &ThemeConfig, dark: bool) -> Palette {
        // A theme with no light half is drawn dark in either mood.
        let dark = dark || theme.dark_only;
        Palette {
            ladder: theme.ladder(dark),
            mark: theme.mark(dark),
            gold: theme.gold(dark),
            purple: theme.purple(dark),
            green: theme.green(dark),
            azure: theme.azure(dark),
            amber: theme.amber(dark),
            orange: theme.orange(dark),
            pink: theme.pink(dark),
            cyan: theme.cyan(dark),
            lime: theme.lime(dark),
            fill: theme.fill,
            pinned: match dark {
                true => theme.pinned,
                false => theme.pinned_light,
            },
            prose: match dark {
                true => theme.prose_dark,
                false => theme.prose_light,
            },
            paint: theme.ground == Ground::Paint,
            faded: 0,
            inactive: fade_of(theme.inactive),
            focus: fade_of(theme.focus),
        }
    }

    /// How far an accent goes toward the page when the ink goes `faded`:
    /// further, since an accent is louder (55% when the ink went 26%), and
    /// never all the way, so a link stays a link.
    fn accent_share(self) -> i64 {
        (i64::from(self.faded) * 55 / 26).min(850)
    }

    /// **`under`, marked `depth` rungs toward the ink** — the one way anything
    /// is laid over anything else (#488).
    ///
    /// Warning: **A mark is a displacement, not a position.** A rung is an absolute
    /// place on the line from 墨 to 紙, so 第 86 檔 means 「four rungs off the
    /// paper」 *and only on the paper*: a table banded at 第 86 inside a `:::`
    /// would keep the colour it would have had on the page, and read as a patch
    /// glued onto the callout rather than a row of it.
    ///
    /// The model is the one a designer would reach for — a translucent sheet
    /// laid over whatever is behind — and it is the same arithmetic the ladder
    /// already uses, applied as a **vector**: `depth` rungs of the 墨→紙
    /// distance, subtracted from `under`. On the paper that is exactly
    /// [`Palette::at`] of the rung it names, so nothing on an ordinary page moves;
    /// over a wash it is that wash, the same amount deeper.
    ///
    /// Negative `depth` lifts instead, toward the paper: that is what a quiet
    /// ink is, and why [`Palette::marked`] is this function with the sign flipped.
    pub fn over(self, under: Color, depth: i32) -> Color {
        let Color::Rgb(r, g, b) = under else {
            return under;
        };
        // A light ladder is spaced by contrast, so its shift is a ratio, not
        // a difference — see `Ladder::shift`.
        if self.ladder.light() {
            let (r, g, b) = self.ladder.shift((r, g, b), -depth);
            return Color::Rgb(r, g, b);
        }
        let (ir, ig, ib) = self.ladder.ink;
        let (pr, pg, pb) = self.ladder.paper;
        // Warning: **Rounded, not truncated.** `Ladder::step` rounds half up, and a
        // mark that is one unit off it is a second colour for the same rung —
        // `over(paper, PAPER - WORD_TINT)` has to *be* `at(WORD_TINT)`, or the
        // claim that an ordinary page does not move is one unit false.
        let full = f64::from(rung::PAPER);
        let shift = |c: u8, ink: u8, paper: u8| -> u8 {
            let step = (f64::from(paper) - f64::from(ink)) * f64::from(depth) / full;
            (f64::from(c) - step).round().clamp(0.0, 255.0) as u8
        };
        Color::Rgb(shift(r, ir, pr), shift(g, ig, pg), shift(b, ib, pb))
    }

    /// The word mark, laid over whatever the writing already carries.
    ///
    /// The same displacement [`Palette::over`] does for a ground, with the sign the
    /// other way: 「fifteen rungs quieter than what is there」. On plain prose
    /// that is [`rung::WORD_INK`] exactly; on a link it is that link's 藍, a
    /// step back — which is how a coloured run can show word boundaries and
    /// stay the colour it is.
    pub fn marked(self, ink: Color, depth: u16) -> Color {
        self.over(ink, -i32::from(depth))
    }

    /// The same palette, a rung back: the half that is only being read.
    pub fn faded(self) -> Palette {
        Palette {
            faded: self.inactive,
            ..self
        }
    }

    /// **A window you are only reading**: [`Self::faded`], or with focus mode
    /// on as far back as focus mode stands a paragraph, so that the
    /// paragraph being written is the one thing at full ink on the screen.
    pub fn reading(self, focus_mode: bool) -> Palette {
        Palette {
            faded: match focus_mode {
                true => self.inactive.max(self.focus),
                false => self.inactive,
            },
            ..self
        }
    }

    /// The same palette as focus mode stands a paragraph back.
    pub fn stood_back(self) -> Palette {
        Palette {
            faded: self.focus,
            ..self
        }
    }

    /// One rung, as a colour.
    pub fn at(self, rung: u16) -> Color {
        let rung = match self.faded > 0 {
            // Toward the page, not toward the ink: a quiet pane is *further
            // away*, and a ground it carries (a band, a selection) goes with
            // it so the whole half recedes together.
            //
            // **A fraction of what is left, not a fixed 260 rungs.** Adding
            // ran out of ladder: everything at 740 and above landed exactly on
            // the paper, so on a stood-back row the word tint, the tint past
            // the measure, the search band and the colour indent squares did
            // not recede — they vanished, which is a different statement.
            // Scaling the *remaining* distance keeps the rungs in order and in
            // sight: the writing fades by the whole of the setting, and every
            // rung lighter than it by the same share of what it has left.
            true => {
                let rung = rung.min(yumete_config::rung::PAPER);
                let room = (yumete_config::rung::PAPER - rung) as u32;
                (rung as u32 + room * self.faded / 1000) as u16
            }
            false => rung,
        };
        let (r, g, b) = self.ladder.step(rung);
        Color::Rgb(r, g, b)
    }

    /// The writing, and anything that *is* the writing.
    pub fn text(self) -> Color {
        self.at(rung::TEXT)
    }

    /// The terminal's own caret, as three bytes for OSC 12 (#493).
    ///
    /// **Rung 0 — the ink itself**, which is the one thing on the page it has
    /// to be: the block is drawn *over* a character and the character has to
    /// stay readable against it, and the ladder's two ends are calibrated to
    /// exactly that. It is also the only cursor colour that is right in both
    /// moods without a second rule — white caret on a dark page, black caret
    /// on a light one, which is what the reader asked for.
    ///
    /// Not a `Color`: OSC 12 wants the numbers, and `Color::Rgb` is the wrong
    /// shape to carry them out of here.
    pub fn caret(self) -> Rgb {
        self.ladder.step(rung::TEXT)
    }

    /// The paper, as three bytes — the other half of what OSC 10/11 tell the
    /// terminal (#502). Same reason [`Self::caret`] is not a `Color`.
    pub fn paper_bytes(self) -> Rgb {
        self.ladder.paper
    }
    /// 旁註 — read it, but it is not the prose: a reading, a 拆分, a
    /// candidate's number. [`yumete_config::rung::ASIDE`].
    pub fn quiet(self) -> Color {
        self.at(rung::ASIDE)
    }
    /// Furniture: line numbers, an unlit tab, a key's label, a 批注.
    pub fn furniture(self) -> Color {
        self.at(rung::FURNITURE)
    }

    /// The ruler over a table's columns — read, not glanced at (#232).
    pub fn ruler(self) -> Color {
        self.at(rung::RULER)
    }
    /// The markup itself.
    pub fn marker(self) -> Color {
        self.at(rung::MARKER)
    }
    /// A rule: a ring, an edge, a 稿紙 tick.
    pub fn rule(self) -> Color {
        self.at(rung::RULE)
    }
    /// A scrollbar's thumb: a shade quieter than a rule
    /// ([`yumete_config::rung::SCROLLBAR`]).
    pub fn scrollbar(self) -> Color {
        self.at(rung::SCROLLBAR)
    }
    /// A scrollbar's track: the ground of its whole column, thumb or none
    /// ([`yumete_config::rung::SCROLLBAR_TRACK`]).
    pub fn scrollbar_track(self) -> Color {
        self.at(rung::SCROLLBAR_TRACK)
    }
    /// Chrome, raised one notch off the page.
    pub fn chrome(self) -> Color {
        self.at(rung::CHROME)
    }
    /// A quiet ground.
    pub fn band(self) -> Color {
        self.at(rung::BAND)
    }
    /// **反顯自己算出來，別交給終端**。
    ///
    /// Warning: **一個漢字兩格，而第二格 ratatui 從來不發**——`Buffer::diff` 碰上一個
    /// 寬符號就 `to_skip = 1`。那半格長什麽樣由終端自己說，而兩
    /// 家說法不同：Windows 上**顏色跟着頭一格走，屬性不跟**。交給終端的話，同一頁上
    /// 選區（`bg(…)`，顏色）滿格，而光標（`Modifier::REVERSED`，屬性）只亮左半格。
    /// macOS 那幾個終端兩樣都跟，所以那一端看不見。
    ///
    /// 紙當墨、墨當紙，畫出來與終端的反顯逐像素相同，而送出去的是顏色。別的修飾（粗、斜）
    /// 原樣留着——反顯換掉的只是那兩個顏色。
    pub fn reversed(self, style: Style) -> Style {
        let fg = style.bg.unwrap_or_else(|| self.paper());
        let bg = style.fg.unwrap_or_else(|| self.text());
        style.fg(fg).bg(bg).remove_modifier(Modifier::REVERSED)
    }

    /// The selection's ground — and only its ground.
    pub fn selection(self) -> Color {
        self.at(rung::SELECTION)
    }
    /// The page.
    pub fn paper(self) -> Color {
        self.at(rung::PAPER)
    }
    /// 金 — 這不是正文.
    ///
    /// The page's ladder is a run of greys, on purpose, so the one warm colour
    /// on the screen is worth looking at: a heading, the column and the row a
    /// grid's caret is in, the name beside a value. It is the only thing here that is not a quantity
    /// of ink and not 朱.
    pub fn gold(self) -> Color {
        self.accent(self.gold)
    }

    /// **The ink a glyph on a 金 ground is drawn in**: of the paper and the
    /// writing, whichever stands further from 金, so the answer holds in a
    /// theme whose 金 is light and in one whose 金 is dark.
    pub fn on_gold(self) -> Color {
        let gold = self.gold();
        match contrast(self.paper(), gold) >= contrast(self.text(), gold) {
            true => self.paper(),
            false => self.text(),
        }
    }

    /// A colour the theme copied from elsewhere, in this pane's weight — `None`
    /// for a theme of this editor's own.
    pub fn pinned(self, pick: impl Fn(&yumete_config::Pinned) -> (u8, u8, u8)) -> Option<Color> {
        self.pinned.map(|p| self.accent(pick(&p)))
    }

    /// A yes-or-no the borrowed theme states — whether its comments lean, say.
    pub fn pinned_says(self, pick: impl Fn(&yumete_config::Pinned) -> bool) -> bool {
        self.pinned.is_some_and(|p| pick(&p))
    }

    /// A hue the theme gives one of the prose's own marks — `None` when it
    /// marks them by weight alone.
    pub fn prose(self, pick: impl Fn(&yumete_config::Prose) -> (u8, u8, u8)) -> Option<Color> {
        self.prose.map(|p| self.accent(pick(&p)))
    }

    /// Whether the theme copies its code and Markdown colours from elsewhere.
    pub fn borrowed(self) -> bool {
        self.pinned.is_some()
    }

    /// 朱 — 這裏不對.
    pub fn mark(self) -> Color {
        self.accent(self.mark)
    }

    /// 紫（一至三品）— a literal: 行内代碼, a fence, anything that must be
    /// read character for character.
    pub fn purple(self) -> Color {
        self.accent(self.purple)
    }

    /// 綠（六至七品）— 引用: someone else's words.
    pub fn green(self) -> Color {
        self.accent(self.green)
    }

    /// 藍（八至九品）— a 鏈接: an address, the lowest rank on the page.
    pub fn azure(self) -> Color {
        self.accent(self.azure)
    }

    /// 黃（皇室）— a `[!WARNING]`. Under 金, which is the emperor's.
    pub fn amber(self) -> Color {
        self.accent(self.amber)
    }

    /// 橙 — 朱's second tone: a number in a fence. Never 「這裏不對」.
    pub fn orange(self) -> Color {
        self.accent(self.orange)
    }

    /// 粉 — 紫's second tone.
    pub fn pink(self) -> Color {
        self.accent(self.pink)
    }

    /// 青 — 藍's second tone.
    pub fn cyan(self) -> Color {
        self.accent(self.cyan)
    }

    /// 黃綠 — 綠's second tone.
    pub fn lime(self) -> Color {
        self.accent(self.lime)
    }

    /// Whether coloured runs are also given a ground (`:theme-fill`).
    ///
    /// Off by default: the backtick and the `>` are drawn, so a run's extent
    /// is already on the page, and a ground behind it answers a question that
    /// has been answered. On for a reader who wants the code in a box.
    pub fn fill(self) -> bool {
        self.fill
    }

    /// An accent, taken back with the rest when the half is only being read.
    fn accent(self, (r, g, b): (u8, u8, u8)) -> Color {
        if self.faded == 0 {
            return Color::Rgb(r, g, b);
        }
        let paper = self.ladder.paper;
        let share = self.accent_share();
        let mix =
            |a: u8, b: u8| -> u8 { ((a as i64) + (b as i64 - a as i64) * share / 1000) as u8 };
        Color::Rgb(mix(r, paper.0), mix(g, paper.1), mix(b, paper.2))
    }
    /// A highlighter's ground — **金**, washed toward the page.
    ///
    /// `==marked==` is the reader's own pen, and a pen is not a correction: 朱
    /// says 這裏不對 and belongs to errors and hits, 金 says 「not the prose」
    /// and belongs to everything a reader puts *on* the prose. They were both
    /// 朱 — one washed 78%, the other 91% — and thirteen points of the same hue
    /// is not a difference anybody can see on a dark ground.
    ///
    /// It also puts the highlight where a highlighter actually is: yellow in
    /// 墨香, malachite in 莫高, ash-green in 陶窯 — the theme's own second
    /// colour, whatever that theme decided it was.
    pub fn wash(self) -> Color {
        // **A fixed *look*, not a fixed mix.** 72% of the way to the page is a
        // different amount of visible in every theme — on 藍曬 it landed a
        // hair from the word tint, which is the very confusion this separation
        // was made to end. So the wash is chosen to sit a set distance off the
        // page (about 1.9:1, a ground a reader sees without reading it), and
        // is pushed further toward the page only if the writing on it would
        // otherwise fall under 4.5:1.
        self.washed_to(self.gold, 1.9, 4.5)
    }

    /// **同屏別的那幾處命中**——比 [`Palette::wash`] 更淡的一層，防止混淆。
    ///
    /// 兩種標記各說一件事：站着的那一處說「按 `r` 它會變成這樣」，別的那幾處說
    /// 「這裏也有一處」。同一個距離的話，眼睛分不出哪一處是自己站着的——而站在
    /// 哪一處正是替換這件事唯一要緊的信息。
    ///
    /// 1.35:1，比 1.9 更靠近紙。同一個色相，所以它們讀起來仍是同一族。
    pub fn faint_wash(self) -> Color {
        self.washed_to(self.gold, 1.35, 4.5)
    }

    /// The same wash, for any of the 品色 — what a `:::` block sits on (#459).
    ///
    /// Warning: **This is why the four callouts differ by hue.** Four *greys*
    /// would be 1.4–2.4 ΔE apart, which is below the threshold at which two
    /// flat grounds can be told apart at all. A hue
    /// held at a fixed distance off the page is a different proposition: the
    /// distance does the work of 「這是一塊」 and the hue does the work of
    /// 「哪一塊」, and neither is asked to do the other's job.
    /// Warning: **1.5:1, not [`Palette::wash`]'s 1.9** (#465). That number is right
    /// for a small wash — a `==標記==` is a few characters and needs to be
    /// found. A callout is a paragraph of prose the reader is meant to *read*,
    /// four of them are coloured, and a saturated hue reads louder than a grey
    /// at the same distance: at 1.9 the writing inside comes out at 5.8:1, the
    /// lowest contrast anywhere on a page whose prose is otherwise over 9. 1.5
    /// puts it at 7.4 and the block is still unmistakably a block — the table
    /// stripe beside it is 1.09.
    pub fn washed(self, accent: Accent) -> Color {
        let colour = self.accent_colour(accent);
        // Warning: **Close to the page, and closer on a light one** (#489).
        //
        // This began at 1.5:1 both ways, which is a *field* of colour, not a
        // pane of glass over the paper: 「太濃了……髒的要死」, 「侵略性太强」.
        // Two measurements settled where it belongs.
        //
        // **One.** The same ratio is the same ΔL* on either page — 1.5:1 is
        // fifteen points of L* in both moods — and nothing like the same
        // weight. A tint on a page the eye has adapted to *takes light away*
        // from a field twenty lines tall; the same step on a dark page adds a
        // little to one that was giving off none. So the light page gets the
        // smaller number.
        //
        // **Two.** A table's alternating rows sit at 1.13:1 and are read at a
        // glance across one row — and a callout is fifteen times that area.
        // 「面積大，對比可以低」 sets the floor, and these are under it, which
        // is why they can be this quiet and still be seen.
        //
        // Warning: **The saturation does not come down with them.** Lowering both is
        // what made the first attempt grey: the colour has to stay itself and
        // only move toward the page. 「保證本色的狀態下讓他更淡。」
        let off_page = match luminance(self.page_colour()) < luminance(self.text()) {
            true => 1.12,
            false => 1.08,
        };
        self.tinted(colour, off_page)
    }

    /// The raw three bytes behind one of the 品色.
    fn accent_colour(self, accent: Accent) -> (u8, u8, u8) {
        match accent {
            Accent::Gold => self.gold,
            Accent::Mark => self.mark,
            Accent::Purple => self.purple,
            Accent::Green => self.green,
            Accent::Azure => self.azure,
            Accent::Amber => self.amber,
        }
    }

    /// A ground for a **short run** of one of the 品色 — a diff's changed
    /// word, not a callout's field (#499).
    ///
    /// Warning: **Louder than [`Self::washed`], and that is not an inconsistency:
    /// a ground's loudness has to be set by its area.** 1.5:1 over a paragraph
    /// of prose was 「侵略性太强」 and became 1.08–1.12 for the callouts; the
    /// same 1.5 under two characters is barely a tint, and those two characters
    /// are the entire point of the line they are on. The reader is *hunting*
    /// here, not reading — the nearest thing on the page is `==標記==`, which
    /// sits at 1.9 for exactly that reason.
    pub fn short_wash(self, accent: Accent) -> Color {
        self.tinted(self.accent_colour(accent), 1.5)
    }

    /// 改動條那一格的底色——行號旁邊一欄寬的那一條（#55/#298）。
    ///
    /// Warning: **比 [`Self::short_wash`] 還響，理由還是面積。** 一段 `:::` 的底色
    /// 攤在二十行上，1.08–1.12 就夠了；`==標記==` 是幾個字，1.5；這一條是
    /// **一欄寬**，全頁最小的一塊有顏色的地方，而且它旁邊永遠是行號那一片灰。
    /// 3:1 是「一欄寬的東西還認得出是綠是藍」的下限，也就是 WCAG 給非文字元素
    /// 定的那個數——這一格正是一個非文字元素。
    ///
    /// 走 `Self::tinted` 而不是直接拿 `accent()` 當底色：原色那一檔是**給字
    /// 用的**，鋪成底色在亮暗兩個心情下響度差得遠，而 `tinted` 只動明度、把飽
    /// 和度夾在同一條帶子裏，亮頁往下走、暗頁往上走，兩邊一樣重。
    pub fn vcs(self, accent: Accent) -> Color {
        self.tinted(self.accent_colour(accent), 3.0)
    }

    /// The paper, as a colour — the ground everything else is measured against.
    fn page_colour(self) -> Color {
        Color::Rgb(
            self.ladder.paper.0,
            self.ladder.paper.1,
            self.ladder.paper.2,
        )
    }

    /// A ground of `accent`'s **hue**, set `off_page` away from the paper.
    ///
    /// Warning: **Not a mix toward the paper** (#487). `washed_to` walks the straight
    /// line from the accent to the page, which works when the accent is on the
    /// far side of the page in luminance — a bright colour on a dark page — and
    /// falls apart the other way round. In the light mood the accents are
    /// *dark* (`#8A5F12` for 黃), so the walk from there to cream goes through
    /// brown-grey: measured, the five callouts came out at **10–20 saturation
    /// against the paper's 46**, twelve to seventeen points of lightness below
    /// it. They were not pale colours, they were dirty greys. 「亮色模式下……底
    /// 色太暗，不是亮色。」
    ///
    /// So the hue is kept and only the **lightness** moves, away from the page
    /// until the ground sits `off_page` from it — up on a dark page, down on a
    /// light one. Saturation is clamped into a band: under it a ground is a
    /// grey whatever its hue says, over it the luminous hues (green, yellow)
    /// shout while blue and purple whisper, because equal saturation is not
    /// equal loudness.
    fn tinted(self, accent: (u8, u8, u8), off_page: f64) -> Color {
        /// A ground below this is a grey; above it, the luminous hues shout.
        const BAND: (f64, f64) = (22.0, 42.0);
        let paper = self.page_colour();
        let (hue, _, sat) = to_hsl(accent);
        let (page_hue, page_light, page_sat) = to_hsl(self.ladder.paper);
        // Warning: **A tint the paper's own hue has to out-saturate the paper**
        // (#490). 墨香's light page is a warm cream at 45° and 46 saturation,
        // and 黃 sits at 39° — six degrees away, and *under* the paper in
        // saturation. So it did not read as yellow, it read as cream with the
        // light knocked out of it: 「黃色有些不夠純」. The other four are a
        // hundred degrees off and never meet this.
        //
        // Only the hue near the page's needs it, and only enough to be seen as
        // a colour of its own — so the floor is the page's saturation with a
        // margin, and every other accent keeps the band.
        //
        // Warning: **And only when the page is a colour at all.** The dark page is a
        // near-neutral that happens to compute a hue (216°, at 9 saturation),
        // and 藍 lands 16° from it — so without this the dark mood lifted the
        // blue to 58 and the rule fired where there was nothing to collide
        // with. A page nobody would call yellow cannot swallow a yellow.
        let near = page_sat > 25.0 && {
            let apart = (hue - page_hue).abs();
            apart.min(360.0 - apart) < 30.0
        };
        let sat = match near {
            true => sat.clamp((page_sat + 15.0).min(100.0), 100.0),
            false => sat.clamp(BAND.0, BAND.1),
        };
        // Away from the page: a dark page is lifted, a light one is lowered.
        let up = luminance(paper) < luminance(self.text());
        let step = if up { 0.4 } else { -0.4 };
        let mut light = page_light;
        for _ in 0..300 {
            light += step;
            if !(0.0..=100.0).contains(&light) {
                break;
            }
            let ground = from_hsl(hue, light, sat);
            if contrast(ground, paper) >= off_page {
                return ground;
            }
        }
        from_hsl(hue, page_light, sat)
    }

    /// An accent washed toward the page until it sits `off_page` from it —
    /// and further, if the writing on it would not clear `readable`.
    fn washed_to(self, accent: (u8, u8, u8), off_page: f64, readable: f64) -> Color {
        let paper = Color::Rgb(
            self.ladder.paper.0,
            self.ladder.paper.1,
            self.ladder.paper.2,
        );
        let text = self.text();
        let mut chosen = self.washed_toward(accent, 90);
        // From the page outward: the first mix that is far enough off the page
        // and still carries the writing.
        for percent in (30..=90).rev().step_by(2) {
            let ground = self.washed_toward(accent, percent);
            if contrast(ground, paper) >= off_page {
                if contrast(text, ground) >= readable {
                    return ground;
                }
                // Too dim for the writing: keep the last one that was not.
                return chosen;
            }
            chosen = ground;
        }
        chosen
    }

    /// The word tint, which alternates with bare paper (Feature #24).
    ///
    /// **A rung, not a hue.** A square that belongs to the same word as its
    /// neighbour is a hair off the paper and nothing more — see
    /// [`yumete_config::rung::WORD_TINT`]. Being on the ladder, it follows the mood
    /// and the theme without carrying any of the accents' meanings: a word
    /// boundary is structure, not a mark somebody made.
    pub fn word(self) -> Color {
        self.at(yumete_config::rung::WORD_TINT)
    }

    /// The other way to mark a word: the **writing** a shade back, on paper
    /// left alone (Feature #278).
    ///
    /// [`yumete_config::rung::WORD_INK`] — 第 15 檔, a small step and no more.
    /// It is a rung and not a hue for the same reason [`Palette::word`] is: a word
    /// boundary is structure, not a mark somebody made.
    ///
    /// Warning: **Not `ASIDE`**, which is where this began. That rung means 「not
    /// the prose」, and borrowing it made every second word on the page look
    /// demoted rather than merely bounded.
    pub fn word_ink(self) -> Color {
        self.at(yumete_config::rung::WORD_INK)
    }

    /// The third way: **a second hue at the ink's own brightness** (#501).
    ///
    /// Warning: **One half is the plain ink; only the other takes a colour** (#507).
    /// It gave both halves a hue for a while — warm against cool — on the
    /// reasoning that blue against the near-grey ink reads as 「blue against
    /// white」. True, and the cost was that a page of prose had no plain ink
    /// anywhere on it. 「我觉得还使用 ink 色比较好，这样只有蓝色的那些词才變
    /// 色。」 So the pair is 第 0 檔 against one cool hue, and the page is still
    /// a page of ink.
    ///
    /// Warning: **Lightness is held and only the hue moves** — the opposite of
    /// `Self::tinted`, and for the mirror reason. `word_ink` steps a word
    /// *darker*, and on a page of prose a darker run reads as emphasis whether
    /// or not it was meant to: 「有些字亮有些字暗，亮的像强调」. Hue carries the
    /// same one bit and says nothing about weight — so the blue is bisected to
    /// the ink's **measured** brightness, not given the ink's HSL lightness:
    /// HSL's L is `(max+min)/2` and knows nothing about the eye.
    ///
    /// Warning: **The hue is the theme's 藍, never its 朱 or 綠.** About eight men in
    /// a hundred cannot tell red from green, and this is the one mark on the
    /// page whose entire job is to be told apart. Blue against the page's own
    /// warm ink is a 藍↔黃 difference, which every common form of colour
    /// blindness leaves intact.
    ///
    /// Warning: **Only where the writing is the plain ink.** The answer for a heading
    /// or a link is `None`, and the renderers then leave that run alone.
    /// `word_ink` can step *any* colour back a rung and keep it 金 or 藍; a hue
    /// cannot — rotating a heading's 金 to 藍 does not mark a word boundary, it
    /// throws the heading's own colour away: 「标题本来是金色，现在变成兰黄。连
    /// 接本来是蓝色，现在是兰黄」. A coloured run already stands apart from the
    /// prose, which is most of what the mark buys.
    pub fn word_hue(self, from: Color) -> Option<Color> {
        if from != self.text() {
            return None;
        }
        let Color::Rgb(r, g, b) = from else {
            return None;
        };
        // **先問調色板有沒有顏色可花**。
        //
        // Warning: 【黑白】那一版的本意是「一點顏色都沒有」——#471 把它的三個官服品色都
        // 抹成了灰，而 `local/development.md` 記着 「greys only」。寫死一條偏藍方向、不問
        // 調色板的話，分詞與「換顏色」出廠都開着，深色下正文會畫成 `#D7E9F8`，一片淡藍，
        // 而黑白自己的青是 `#A3A3A3`。
        //
        // 判準是**調色板自己的藍有沒有色度**：有就照舊走那條按眼睛定過的方向（別的九
        // 個主題一個像素都不變），沒有就退回 [`Self::word_ink`] 那一檔——在一個沒有顏
        // 色的主題裏，深淺是剩下的唯一一根軸，而分詞總得看得見。
        if let (Color::Rgb(ar, ag, ab), Color::Rgb(tr, tg, tb)) = (self.azure(), from) {
            let (blue, ink) = (lab((ar, ag, ab)), lab((tr, tg, tb)));
            let chroma = ((blue.1 - ink.1).powi(2) + (blue.2 - ink.2).powi(2)).sqrt();
            // 4 是「肉眼分得出一點色相」的下限（CIE76 的 ΔE 裏 2–3 已經是可見）。
            if chroma < 4.0 {
                return Some(self.word_ink());
            }
        }
        // **A luminance-neutral direction, walked in linear light.** Summed
        // against the luminance weights this vector comes to 0.026 — so moving
        // along it changes the hue and leaves the brightness where it was,
        // which is the whole point of this mark. Its direction is the one
        // approved by eye (`#D2CEC4` → `#C4D1D7`), normalised: less red,
        // a little more green, more blue.
        const TOWARD_BLUE: (f64, f64, f64) = (-0.5821, 0.1284, 0.8029);
        let base = (linear(r), linear(g), linear(b));
        let walk = |k: f64| -> (u8, u8, u8) {
            (
                srgb(base.0 + k * TOWARD_BLUE.0),
                srgb(base.1 + k * TOWARD_BLUE.1),
                srgb(base.2 + k * TOWARD_BLUE.2),
            )
        };
        let here = lab((r, g, b));
        let want = word_hue_chroma(here.0);
        // How far to walk is found, not fixed: near black a small step in
        // linear light is a large step in what the terminal draws.
        let mut lo = 0.0;
        let mut hi = 2.0;
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            let there = lab(walk(mid));
            let apart = ((there.1 - here.1).powi(2) + (there.2 - here.2).powi(2)).sqrt();
            match apart < want {
                true => lo = mid,
                false => hi = mid,
            }
        }
        let (nr, ng, nb) = walk((lo + hi) / 2.0);
        Some(Color::Rgb(nr, ng, nb))
    }

    /// The rule a `line` word mark draws — see `RULE_BACK` (#501).
    ///
    /// Warning: **Not 35.** It began on FURNITURE — line numbers, an unlit tab — and
    /// the answer was 「不够淡」. Markdown already spends the solid underline on
    /// a link, so this one has to be visibly the quieter of the two.
    ///
    /// Warning: **And it is not drawn on a link at all.** Composing it over the
    /// link's own 藍 the way a table band composes over a callout was tried and
    /// measured `#002857`, which on a dark page is a black line: 「那个蓝色线，
    /// 深的看不出来了都」. So the rule that stands is the simple one — 「链接就
    /// 是用链接颜色 overwrite 掉分词下划线」 — and it is the renderers that
    /// enforce it, by leaving alone any cell that is underlined already.
    pub fn word_rule(self) -> Color {
        self.at(RULE_BACK)
    }

    /// An accent, `percent` of the way to the page.
    fn washed_toward(self, accent: (u8, u8, u8), percent: i64) -> Color {
        // A read-only half takes its accents back with everything else.
        let percent = match self.faded > 0 {
            true => percent + (100 - percent) * self.accent_share() / 1000,
            false => percent,
        };
        let (paper, accent) = (self.ladder.paper, accent);
        let mix = |a: u8, b: u8| -> u8 {
            let (a, b) = (a as i64, b as i64);
            ((a * 100 + (b - a) * percent) / 100) as u8
        };
        Color::Rgb(
            mix(accent.0, paper.0),
            mix(accent.1, paper.1),
            mix(accent.2, paper.2),
        )
    }

    /// The page's own style: ink on paper, or nothing at all.
    ///
    /// `[theme] ground = "terminal"` gives the ground back to the reader, for
    /// somebody whose terminal palette is a decision they have already made.
    /// Nothing else in here changes — the ladder still says how far back a
    /// thing reads, which is the part that carries meaning.
    pub fn page(self) -> Style {
        match self.paint {
            true => Style::default().fg(self.text()).bg(self.paper()),
            false => Style::default(),
        }
    }

    /// A ground, on a page that may not have one of its own.
    ///
    /// With the page unpainted a band still has to be *a* colour or it would be
    /// invisible, so it keeps its rung; only the page itself is given back.
    pub fn ground(self, rung: u16) -> Style {
        Style::default().bg(self.at(rung))
    }

    /// The **第 100 檔** ground — as far into the theme's own colour as the
    /// ladder goes, and the only place that is not the page.
    ///
    /// See `rung::DEEP`: the ladder runs 墨 → 紙 → 更沉, which is 反主題色 →
    /// 主題色, so this is darker on a dark theme and lighter on a light one
    /// without anything here having to ask which.
    ///
    /// **Unless the ladder has run out**: a pure white
    /// paper — github's light one — has nothing lighter to give, 第 100 檔
    /// clamps back onto the page, and the status bar disappears into it. Then
    /// it turns round and goes as far toward the ink instead (第 80 檔), the
    /// way a light editor's status bar is a step greyer than its page.
    pub fn sunken(self) -> Color {
        use yumete_config::rung::{DEEP, PAPER};
        let deep = self.at(DEEP);
        match contrast(deep, self.at(PAPER)) < 1.05 {
            true => self.at(PAPER - (DEEP - PAPER)),
            false => deep,
        }
    }

    /// Whether the page is painted.
    pub fn paints(self) -> bool {
        self.paint
    }
}

/// Answer a `:theme`, and say where things stand afterwards.
///
/// A theme is two questions — which one, and dark or light — and either may be
/// left out, so a bare `:theme` changes nothing and reports. The config's own
/// `[theme]` is not rewritten: this is for the afternoon the room gets bright,
/// and the file is for what you want every day.
pub fn set_theme(
    config: &Config,
    name: Option<String>,
    mood: Option<yumete_core::command::Mood>,
) -> String {
    use yumete_core::command::Mood;
    if let Some(asked) = &name {
        match yumete_config::ThemeConfig::named(asked) {
            Some(theme) => crate::theme::choose(theme),
            // …unless it is the name the reader gave their *own* theme in the
            // config, which is a theme too.
            None if asked == &config.theme.name => crate::theme::choose(config.theme.clone()),
            None => return say!("theme.no-such-theme", asked),
        }
    }
    if let Some(mood) = mood {
        match mood {
            Mood::Dark => crate::theme::choose_mood(true),
            Mood::Light => crate::theme::choose_mood(false),
            // Back to whatever the terminal said last; a terminal that
            // never answered keeps what the config settled on.
            Mood::System => crate::theme::choose_the_terminals_mood(
                crate::theme::terminal_answer().unwrap_or(crate::theme::dark()),
            ),
        }
    }
    // Warning: **說出來之前先把明暗定下來。** 這一句問
    // `dark()`，而那一格在還沒 settle 過的時候交的是預設值——離屏那條路
    // （`--shot`）正是這樣：`:theme bw` 之後狀態欄會寫「（淺色）」，而 `frame_to` 隨後
    // settle 出來的是深色，**同一幀裏話和畫對不上**。`settle` 對「有人明說過
    // 明暗」是空操作（`CHOSEN_MOOD`），所以上面那一段剛選過的不會被它蓋掉。
    crate::theme::settle(config, crate::theme::terminal_answer());
    // **A theme with no light half is drawn dark whatever the mood says**,
    // so that is what the status line says — and a light mood asked for
    // out loud is answered, not quietly ignored.
    let dark_only = crate::theme::dark_only(config);
    if dark_only && matches!(mood, Some(Mood::Light)) {
        return say!("theme.dark-only", crate::theme::name(config));
    }
    let mood = match crate::theme::dark() || dark_only {
        true => say!("cmd.moods.dark"),
        false => say!("cmd.moods.light"),
    };
    say!("theme.set", crate::theme::name(config), mood)
}

#[cfg(all(test, unix))]
mod span_tests {
    use super::osc_span;

    /// What is left when the OSC 11 answer is cut out is what a person typed.
    #[test]
    fn the_answer_is_cut_out_and_the_typing_is_not() {
        let reply = b"\x1b]11;rgb:1c1c/1c1c/1c1c\x1b\\";
        assert_eq!(&reply[osc_span(reply)], &reply[..]);
        // Typed before the answer arrived, and after it.
        let mixed = b"i\x1b]11;rgb:ffff/ffff/ffff\x07HELLO";
        let span = osc_span(mixed);
        assert_eq!(&mixed[..span.start], b"i");
        assert_eq!(&mixed[span.end..], b"HELLO");
        // A terminal that said nothing recognisable claims nothing.
        assert_eq!(osc_span(b"iHELLO"), 0..0);
    }
}

/// A percent of ink kept, as per thousand of the way to the page.
fn fade_of(percent: u16) -> u32 {
    (100 - u32::from(percent.min(100))) * 10
}

#[cfg(test)]
mod ground_tests {
    use super::contrast;
    use ratatui::style::Color;
    use yumete_config::{rung, Ladder, ThemeConfig};

    /// Two flat grounds need this much between them to be told apart —
    /// `settings_page.rs` measures the same number from the other side.
    const APART: f64 = 1.24;

    fn at(ladder: Ladder, rung: u16) -> Color {
        let (r, g, b) = ladder.step(rung);
        Color::Rgb(r, g, b)
    }

    /// **A scrollbar's thumb is not the rule's grey**, and is seen on every
    /// ground it is drawn on — its track, the paper, the margin past a measure, a raised
    /// status ground and a sunken one (the completion list's) — in every
    /// theme and both moods; a different colour from the selection and the
    /// cursor row too, though neither reaches the bar.
    #[test]
    fn the_thumb_is_its_own_grey_and_seen_on_its_grounds() {
        let names = [
            "ink",
            "one-dark",
            "github",
            "monokai",
            "dracula",
            "tokyo-night",
            "catppuccin",
            "gruvbox",
            "bw",
            "morandi",
        ];
        for name in names {
            let theme = ThemeConfig::named(name).expect("a theme by that name");
            for (mood, ladder) in [("dark", theme.dark), ("light", theme.light)] {
                let thumb = at(ladder, rung::SCROLLBAR);
                let deep = at(ladder, rung::DEEP);
                let sunken = match contrast(deep, at(ladder, rung::PAPER)) < 1.05 {
                    true => at(ladder, rung::PAPER - (rung::DEEP - rung::PAPER)),
                    false => deep,
                };
                for (other, what) in [
                    (
                        at(ladder, rung::RULE),
                        "the rule (a closed sidebar's block)",
                    ),
                    (at(ladder, rung::PAPER), "the paper"),
                    (at(ladder, rung::SCROLLBAR_TRACK), "the track under it"),
                    (at(ladder, rung::BAND), "the margin past a measure"),
                    (at(ladder, rung::CHROME), "a raised ground"),
                    (sunken, "a sunken ground"),
                ] {
                    let ratio = contrast(thumb, other);
                    assert!(
                        ratio >= APART,
                        "{name} {mood}, against {what}: {ratio:.2}:1, under {APART}"
                    );
                }
                for other in [rung::SELECTION, rung::HEAD] {
                    assert_ne!(thumb, at(ladder, other), "{name} {mood}: rung {other}");
                }
                assert_ne!(
                    at(ladder, rung::SCROLLBAR_TRACK),
                    at(ladder, rung::PAPER),
                    "{name} {mood}: the track is not the paper"
                );
            }
        }
    }

    /// **The three grounds that meet inside a table stay a rung apart** — the
    /// claim [`yumete_config::rung::HEAD`] and [`yumete_config::rung::SELECTION`]
    /// are placed by, in every theme and both moods.
    ///
    /// A selection inside a table's cursor row is three grounds nested one in
    /// another — 選區 第 63, 光標行 第 73, 欄底 第 84 — and near the paper end
    /// the rungs compress, so the pair that decides the numbers is whichever
    /// theme has the least contrast to spend. This is also the test that says
    /// there is no room for a *fourth*: it fails on any rung put between them.
    /// **A wash laid over the paper lands on the rung it names, in a light
    /// mood too.** `Palette::over` takes its own branch
    /// on a light ladder, and no other test draws in one: a sign flip there
    /// would send every band and tint toward white with nothing turning red.
    #[test]
    fn a_wash_over_the_paper_is_the_rung_it_names_in_both_moods() {
        use super::Palette;
        for name in [
            "ink",
            "github",
            "tokyo-night",
            "catppuccin",
            "gruvbox",
            "bw",
            "morandi",
        ] {
            let theme = ThemeConfig::named(name).expect("a theme by that name");
            assert_eq!(
                theme.light.step(rung::PAPER),
                theme.light.paper,
                "{name}: the paper rung is the paper"
            );
            for dark in [true, false] {
                let p = Palette::of_theme(&theme, dark);
                for r in [rung::WORD_TINT, rung::BAND, rung::HEAD, rung::SELECTION] {
                    assert_eq!(
                        p.over(p.paper(), i32::from(rung::PAPER - r)),
                        p.at(r),
                        "{name} dark={dark}: a wash {} deep is not rung {r}",
                        rung::PAPER - r
                    );
                }
            }
        }
    }

    /// **The status bar is never the page.** github's light paper is pure
    /// white, so 第 100 檔 clamps back onto it (1.000:1) and the bar would have
    /// no ground of its own; it turns round toward the ink.
    #[test]
    fn the_status_bar_has_a_ground_of_its_own_in_every_theme() {
        use super::Palette;
        for name in [
            "ink",
            "one-dark",
            "github",
            "monokai",
            "dracula",
            "tokyo-night",
            "catppuccin",
            "gruvbox",
            "bw",
            "morandi",
        ] {
            let theme = ThemeConfig::named(name).expect("a theme by that name");
            for dark in [true, false] {
                let p = Palette::of_theme(&theme, dark);
                let apart = super::contrast(p.sunken(), p.paper());
                assert!(
                    apart >= 1.05,
                    "{name} dark={dark}: the status bar is {apart:.3}:1 off the page"
                );
            }
        }
        // Only where the ladder ran out: bw's light bar, 1.08 off, keeps its rung.
        let bw = Palette::of_theme(&ThemeConfig::named("bw").expect("bw"), false);
        assert_eq!(bw.sunken(), bw.at(rung::DEEP));
    }

    #[test]
    fn the_grounds_that_meet_are_a_rung_apart() {
        let names = [
            "ink",
            "one-dark",
            "github",
            "monokai",
            "dracula",
            "tokyo-night",
            "catppuccin",
            "gruvbox",
            "bw",
            "morandi",
        ];
        for name in names {
            let theme = ThemeConfig::named(name).expect("a theme by that name");
            for (mood, ladder) in [("dark", theme.dark), ("light", theme.light)] {
                let selection = at(ladder, rung::SELECTION);
                let head = at(ladder, rung::HEAD);
                let band = at(ladder, rung::BAND);
                for (a, b, pair) in [
                    (selection, head, "選區／光標行"),
                    (head, band, "光標行／欄底"),
                ] {
                    let ratio = contrast(a, b);
                    assert!(
                        ratio >= APART,
                        "{name} {mood} {pair}: {ratio:.2}:1, under {APART}"
                    );
                }
            }
        }
    }
}
