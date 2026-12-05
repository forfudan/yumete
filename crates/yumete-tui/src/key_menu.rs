//! **When a half-pressed sequence's key menu is drawn** (`[editor]
//! key_menu_delay`).
//!
//! The menu lists what each key of a group does — `空格`, `g`, `z`, a count,
//! `f`, `"` — and it covers the text it is drawn over. A reader who types
//! `空格 z` from habit never needs it, and a box that flashes up on every
//! group key is the cost of having it at all. So the menu waits: a fluent
//! sequence is over before the wait is, and a reader who has forgotten what
//! comes next pauses and gets the menu.
//!
//! **Drawing only.** The editor's half-pressed state is the same whether the
//! menu is up or not, so the keys themselves never wait, and `Esc` and the
//! input method see the same sequence either way. While the menu is held
//! back the command row names the group and its right end shows what has
//! been typed, so a waiting group key is never invisible.
//!
//! **Once the menu has been up in a sequence, the next level is drawn at
//! once**: a reader who paused at `空格` and went on to `空格 ,` is still
//! reading menus, and making them wait again at every level would be making
//! them pay twice for one hesitation. A sequence is what the editor says has
//! been typed so far: it lasts from the first key until that is empty again,
//! through any step of it that has no menu of its own (`"a` before an
//! operator), and the clock is told after every key as well as every frame,
//! so a sequence ended and begun again between two frames is a new one.
//!
//! **The alarm rings once a level.** It asks the loop to wake when the
//! level's wait runs out and never again for that level, whether or not the
//! menu then found room to be drawn: a menu with no room (a corner taken by
//! the `:` menu, a terminal too small for the panel) would otherwise ask to
//! be woken at once, every time, for as long as the key is half-pressed.
//!
//! **A still has no time in it**, so a frame drawn outside the live loop
//! (`--shot`, the frame tests, the manual's pictures) counts the wait as
//! passed: the clock is live only once the loop has configured it.

use std::time::{Duration, Instant};

use ratatui::layout::Rect;
use ratatui::Frame;
use yumete_config::Config;
use yumete_core::zong::Layout as WritingLayout;
use yumete_core::Editor;

use crate::panel;

/// The setting as the clock reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// Never drawn: `key_menu_delay` below zero.
    Never,
    /// Drawn after this long; zero is at once.
    After(Duration),
}

impl Wait {
    /// `[editor] key_menu_delay`: below zero is never, else milliseconds.
    pub fn of(delay: i64) -> Wait {
        match u64::try_from(delay) {
            Ok(ms) => Wait::After(Duration::from_millis(ms)),
            Err(_) => Wait::Never,
        }
    }
}

/// The key menu's clock: which sequence is half-pressed, since when, and
/// whether this sequence has already had its menu up.
#[derive(Debug)]
pub struct KeyMenu {
    /// Configured by the live loop; until then every wait counts as passed.
    live: bool,
    wait: Wait,
    /// The sequence the clock is timing: what has been typed and the menu's
    /// title, so `空格` then `空格 ,` is a new level and a new wait.
    timing: Option<(String, String)>,
    /// When that level began.
    since: Option<Instant>,
    /// The menu has been drawn since the sequence began.
    shown: bool,
}

/// What the editor says is half-pressed: what has been typed so far, and the
/// title of the menu of this step when it has one.
pub struct Pending {
    pub typed: String,
    pub menu: Option<String>,
}

impl Default for KeyMenu {
    fn default() -> KeyMenu {
        KeyMenu {
            live: false,
            wait: Wait::After(Duration::ZERO),
            timing: None,
            since: None,
            shown: false,
        }
    }
}

impl KeyMenu {
    /// Take the setting; from now on the clock is live.
    pub fn configure(&mut self, delay: i64) {
        self.live = true;
        self.wait = Wait::of(delay);
    }

    /// **What is half-pressed now**, after every key and once a frame:
    /// nothing typed ends the sequence; a step with no menu keeps it going
    /// with no level to time; a level not seen before starts its wait.
    pub fn follow(&mut self, pending: Pending, now: Instant) {
        match pending.menu {
            None if pending.typed.is_empty() => {
                self.timing = None;
                self.since = None;
                self.shown = false;
            }
            None => {
                self.timing = None;
                self.since = None;
            }
            Some(title) => {
                let level = (pending.typed, title);
                if self.timing.as_ref() != Some(&level) {
                    self.timing = Some(level);
                    self.since = Some(now);
                }
            }
        }
    }

    /// Whether the menu of the level being timed is to be drawn now.
    pub fn wanted(&self, now: Instant, setting: i64) -> bool {
        if self.timing.is_none() {
            return false;
        }
        let wait = match self.live {
            true => self.wait,
            // A still: the setting says whether, never how long.
            false => match Wait::of(setting) {
                Wait::Never => Wait::Never,
                Wait::After(_) => Wait::After(Duration::ZERO),
            },
        };
        match wait {
            Wait::Never => false,
            Wait::After(_) if self.shown => true,
            Wait::After(wait) => self
                .since
                .is_some_and(|t| now.saturating_duration_since(t) >= wait),
        }
    }

    /// What the frame drew: once the menu is up, deeper levels need no wait.
    pub fn drawn(&mut self, yes: bool) {
        self.shown |= yes;
    }

    /// How long until the menu is due, while a level is still waiting for
    /// it; nothing once its wait has run out, drawn or not.
    pub fn due_in(&self, now: Instant) -> Option<Duration> {
        let Wait::After(wait) = self.wait else {
            return None;
        };
        if !self.live || self.shown || self.timing.is_none() {
            return None;
        }
        Some(wait.saturating_sub(now.saturating_duration_since(self.since?)))
            .filter(|left| !left.is_zero())
    }
}

/// **What the editor has half-pressed**, as the key menu's clock reads it
/// (`crate::key_menu`): what has been typed so far, and this step's menu.
pub(crate) fn half_pressed(editor: &Editor) -> crate::key_menu::Pending {
    crate::key_menu::Pending {
        typed: editor.typed_so_far(),
        menu: editor.pending_menu().map(|(title, _)| title),
    }
}

/// The **which-key panel**: what the half-pressed key can be finished with.
///
/// A bordered list, titled in its own top border, in the corner the writing
/// ends at — bottom right in 橫排, bottom left in 縱書, because that is where
/// the eye already is when a line runs out. It replaces the command row for the
/// sequence it is about: two surfaces saying the same thing is the thing this
/// editor keeps taking apart.
///
/// One column while it fits, more when it does not, and taller than half the
/// page only while that saves its meanings from being cut — never over the
/// caret's line (`panel::draw`). Not scrolling: a menu you have to
/// scroll is one you cannot answer at a glance, which is the whole of what it
/// is for.
/// The panel for a half-pressed key sequence — `空格` and every other prefix.
pub(crate) fn draw_which_key(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    bottom: u16,
    caret: crate::chrome::Spot,
) -> Option<Rect> {
    let (title, keys) = editor.pending_menu()?;
    let vertical = editor.layout() == WritingLayout::Vertical;
    panel::draw(
        frame,
        config,
        area,
        bottom,
        caret,
        vertical,
        &panel::Panel {
            stand: panel::Stand::Corner,
            accent: None,
            reading: false,
            scroll: 0,
            title,
            lede: None,
            entry: false,
            body: panel::Body::Keys(
                keys.into_iter()
                    .map(|(k, what)| (k.to_string(), what))
                    .collect(),
            ),
            tag: None,
            which: None,
            typing: false,
            marked: false,
            vertical_text: false,
            code: Vec::new(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(typed: &str) -> Pending {
        Pending {
            typed: typed.to_string(),
            menu: Some(format!("menu of {typed}")),
        }
    }

    fn step(typed: &str) -> Pending {
        Pending {
            typed: typed.to_string(),
            menu: None,
        }
    }

    fn ended() -> Pending {
        step("")
    }

    #[test]
    fn a_still_draws_the_menu_unless_it_is_off() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.follow(level(" "), t);
        assert!(clock.wanted(t, 500), "a still counts the wait as passed");
        assert!(clock.wanted(t, 0));
        assert!(!clock.wanted(t, -1), "off is off in a still too");
        assert_eq!(clock.due_in(t), None, "a still has no alarm to set");
    }

    #[test]
    fn the_menu_waits_and_a_fluent_sequence_never_sees_it() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.configure(500);
        clock.follow(level(" "), t);
        assert!(!clock.wanted(t + Duration::from_millis(499), 500));
        assert_eq!(
            clock.due_in(t + Duration::from_millis(200)),
            Some(Duration::from_millis(300))
        );
        // `空格 z` inside the wait: the sequence ends and nothing was drawn.
        clock.follow(ended(), t + Duration::from_millis(150));
        assert_eq!(clock.due_in(t + Duration::from_millis(150)), None);
        clock.follow(level(" "), t + Duration::from_millis(1000));
        assert!(
            !clock.wanted(t + Duration::from_millis(1400), 500),
            "a new sequence waits afresh"
        );
        assert!(clock.wanted(t + Duration::from_millis(1500), 500));
    }

    #[test]
    fn zero_is_at_once_and_below_zero_is_never() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.configure(0);
        clock.follow(level("g"), t);
        assert!(clock.wanted(t, 0));
        clock.configure(-1);
        assert!(!clock.wanted(t + Duration::from_secs(60), -1));
        assert_eq!(clock.due_in(t), None, "never is no alarm");
    }

    #[test]
    fn once_up_the_next_level_is_drawn_at_once() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.configure(500);
        clock.follow(level(" "), t);
        let later = t + Duration::from_millis(600);
        assert!(clock.wanted(later, 500));
        clock.drawn(true);
        clock.follow(level(" ,"), later);
        assert!(
            clock.wanted(later, 500),
            "a deeper level needs no second wait"
        );
        assert_eq!(clock.due_in(later), None);
    }

    #[test]
    fn a_level_not_drawn_restarts_the_wait_when_the_sequence_moves() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.configure(500);
        clock.follow(level("\""), t);
        // A register named before the menu came up: the next level waits
        // its own full wait, counted from when it began.
        clock.follow(level("\"a"), t + Duration::from_millis(400));
        assert!(!clock.wanted(t + Duration::from_millis(600), 500));
        assert!(clock.wanted(t + Duration::from_millis(900), 500));
        // The same level again, frame after frame, does not restart it.
        clock.follow(level("\"a"), t + Duration::from_millis(850));
        assert!(clock.wanted(t + Duration::from_millis(900), 500));
    }

    #[test]
    fn a_menu_with_no_room_rings_once_and_not_again() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.configure(500);
        clock.follow(level(":\u{12}"), t);
        assert_eq!(
            clock.due_in(t + Duration::from_millis(100)),
            Some(Duration::from_millis(400))
        );
        // The wait runs out and the frame finds no room for the menu.
        let later = t + Duration::from_millis(500);
        assert!(clock.wanted(later, 500));
        clock.drawn(false);
        assert_eq!(
            clock.due_in(later),
            None,
            "no alarm is owed once the wait is over"
        );
        assert_eq!(
            clock.due_in(later + Duration::from_secs(3)),
            None,
            "nor ever again for this level"
        );
        // Still wanted, so the menu is drawn the first time there is room.
        assert!(clock.wanted(later + Duration::from_secs(3), 500));
    }

    #[test]
    fn a_sequence_lasts_until_nothing_is_typed() {
        let t = Instant::now();
        let mut clock = KeyMenu::default();
        clock.configure(500);
        // `"` and a pause: the register menu comes up.
        clock.follow(level("\""), t);
        let up = t + Duration::from_millis(600);
        assert!(clock.wanted(up, 500));
        clock.drawn(true);
        // `"a` has no menu of its own; the sequence goes on.
        clock.follow(step("\"a"), up);
        assert!(!clock.wanted(up, 500), "no level, no menu");
        assert_eq!(clock.due_in(up), None);
        // A group key in the same sequence: its menu comes at once.
        clock.follow(level("\"ag"), up + Duration::from_millis(10));
        assert!(
            clock.wanted(up + Duration::from_millis(10), 500),
            "the menu was seen in this sequence"
        );
        // Esc, then the same group key again: a new sequence, a new wait,
        // though the level looks the same as before.
        clock.follow(ended(), up + Duration::from_millis(20));
        clock.follow(level("\"ag"), up + Duration::from_millis(30));
        assert!(
            !clock.wanted(up + Duration::from_millis(30), 500),
            "a new sequence waits afresh"
        );
    }
}
