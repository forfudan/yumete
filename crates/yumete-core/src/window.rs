//! **Windows**: how the editing area of the screen is divided.
//!
//! The screen has up to four *regions*: the editing windows and the two
//! sidebars. This is the windows' half — a binary tree whose leaves are
//! windows and whose inner nodes say how two halves lie: one **beside** the
//! other, or one **below** the other. The words are positions, not
//! directions, on purpose: on a 縱書 page 「vertical」 already names the way
//! the text runs, and helix's 「vertical split」 cuts the screen the other
//! way round from what the word says.
//!
//! Everything here is geometry and bookkeeping over ids. What a window
//! shows — its buffer, its place in it — is the editor's (`Pane`), and what
//! it scrolls to is the front end's. The tree never looks inside a window.
//!
//! The editing areas are windows and
//! the sidebars stay sidebars, with 「region」 the word for either; any number
//! of windows, limited by the room on screen rather than by a count; helix's
//! keys open them, `C-w v` beside and `C-w s` below; a new window shows the
//! buffer of the one it was split from, and from then on each window shows
//! its own.

/// A window's name for its whole life. Never reused, so a stale id is a
/// miss, not somebody else's window.
pub type WindowId = u64;

/// How two halves of a split lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    /// Side by side: the second half to the right of the first — or to its
    /// left when the split was opened from the right, as one opened from a
    /// 縱書 page is. Which of the two is the split's own, kept from when it
    /// was made: switching the layout moves no window.
    Beside,
    /// One above the other: the second half under the first.
    Below,
}

/// A rectangle of cells, in the front end's terms but without its types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Area {
    pub fn new(x: u16, y: u16, width: u16, height: u16) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    fn contains(&self, x: u16, y: u16) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Window(WindowId),
    /// `rtl`: a **beside** split laid out from the right, its first half on
    /// the right. Always `false` below, so a column is one column however
    /// its splits were made.
    ///
    /// `shares`: **the weight of each half in its row**, the row's room
    /// being shared in proportion to them. A run of splits lying alike is
    /// one row, so a half that only carries the run on has no weight of
    /// its own: its number is the sum of the weights under it, which is
    /// what it weighs the moment the run is taken apart.
    Split {
        how: Split,
        rtl: bool,
        first: Box<Node>,
        second: Box<Node>,
        shares: (u32, u32),
    },
}

/// The tree of windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Windows {
    root: Node,
    next: WindowId,
    /// The window laid over the whole area while the others wait, the tree
    /// as it was ([`Self::zoom`]).
    zoomed: Option<WindowId>,
}

/// **The smallest a window is left**: what a split is refused under,
/// where a resize stops, and what a window is laid out with while its row
/// has the room ([`parts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Floors {
    pub columns: u16,
    pub rows: u16,
}

/// A window's floors: a few columns of text, and two rows over its status
/// line.
pub const FLOORS: Floors = Floors {
    columns: 8,
    rows: 3,
};

/// What a resize asks for, in cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    To(u16),
    By(i32),
    /// As large as the floors of the others in the row allow.
    Most,
}

/// One window's place on screen, and the rule drawn after it when it has a
/// sibling: a row under it, or a column beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub id: WindowId,
    pub area: Area,
}

/// A rule between two halves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub area: Area,
    pub how: Split,
    /// The window touching the rule on its near side (the last of the first
    /// half) and on its far side (the first of the second half) — a caption
    /// on the rule names whichever of them is being read, not written.
    pub first: WindowId,
    pub second: WindowId,
}

impl Default for Windows {
    fn default() -> Windows {
        Windows {
            root: Node::Window(1),
            next: 2,
            zoomed: None,
        }
    }
}

impl Windows {
    /// One window, id 1.
    pub fn one() -> Windows {
        Windows::default()
    }

    /// Every window in tree order — first halves before second halves.
    ///
    /// **This is the order `C-w w` walks and the order the front end keeps
    /// its viewports in**, so a split never makes a window change its index
    /// from under its scroll.
    pub fn leaves(&self) -> Vec<WindowId> {
        fn walk(node: &Node, out: &mut Vec<WindowId>) {
            match node {
                Node::Window(id) => out.push(*id),
                Node::Split { first, second, .. } => {
                    walk(first, out);
                    walk(second, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    pub fn len(&self) -> usize {
        self.leaves().len()
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn has(&self, id: WindowId) -> bool {
        self.leaves().contains(&id)
    }

    /// Where `id` stands in [`Self::leaves`].
    pub fn index_of(&self, id: WindowId) -> Option<usize> {
        self.leaves().iter().position(|&w| w == id)
    }

    /// Split window `at` and hand back the new window, which takes the
    /// second half — below, or to the right. `None` when `at` is no window.
    pub fn split(&mut self, at: WindowId, how: Split) -> Option<WindowId> {
        self.split_on(at, how, false, false)
    }

    /// [`Self::split`], the new window going `before` `at` — above it or
    /// to its left, as vim's `:split` and `:vsplit` open one
    /// (`nosplitbelow`, `nosplitright`; measured in nvim). `rtl`
    /// lays a **beside** split out from the right, its first half on the
    /// right, as one opened from a 縱書 page is; the split keeps it.
    pub fn split_on(
        &mut self,
        at: WindowId,
        how: Split,
        before: bool,
        rtl: bool,
    ) -> Option<WindowId> {
        fn go(
            node: &mut Node,
            at: WindowId,
            how: Split,
            rtl: bool,
            fresh: WindowId,
            before: bool,
        ) -> bool {
            match node {
                Node::Window(id) if *id == at => {
                    let (first, second) = match before {
                        true => (fresh, at),
                        false => (at, fresh),
                    };
                    *node = Node::Split {
                        how,
                        rtl,
                        first: Box::new(Node::Window(first)),
                        second: Box::new(Node::Window(second)),
                        shares: (1, 1),
                    };
                    true
                }
                Node::Window(_) => false,
                Node::Split { first, second, .. } => {
                    go(first, at, how, rtl, fresh, before)
                        || go(second, at, how, rtl, fresh, before)
                }
            }
        }
        let fresh = self.next;
        let (row, was_at) = self.row_weights(at);
        if !go(
            &mut self.root,
            at,
            how,
            rtl && how == Split::Beside,
            fresh,
            before,
        ) {
            return None;
        }
        self.next += 1;
        self.zoomed = None;
        self.edit_row_of(fresh, |weights, _, _| {
            // Split across its row, the two are a row of their own.
            if row.len() < 2 || weights.len() != row.len() + 1 {
                return;
            }
            if shares_equally(all_alike(&row)) {
                return weights.fill(1);
            }
            // The two halves share what the window had, less the rule that
            // now stands between them, and the row's others keep theirs.
            let whole = row[was_at]
                .saturating_sub(u32::from(how == Split::Beside))
                .max(2);
            weights[..was_at].copy_from_slice(&row[..was_at]);
            weights[was_at] = whole - whole / 2;
            weights[was_at + 1] = whole / 2;
            weights[was_at + 2..].copy_from_slice(&row[was_at + 1..]);
        });
        self.mend();
        Some(fresh)
    }

    /// Close window `id`; its sibling takes the whole of their split. The
    /// last window cannot be closed: `false`.
    ///
    /// **Its room goes to its heir** ([`Self::heir`]) in a row sized by
    /// hand, so a window split and its new window closed is the size it
    /// was; a row nobody sized stays equal.
    pub fn close(&mut self, id: WindowId) -> bool {
        if self.len() < 2 || !self.has(id) {
            return false;
        }
        self.zoomed = None;
        // The window weighs nothing before it goes, so every sum above it
        // is already the sum without it.
        self.edit_row_of(id, |weights, at, how| {
            let untouched = all_alike(weights);
            let gone = std::mem::take(&mut weights[at]);
            let heir = heir_in_a_row(at, weights.len());
            match shares_equally(untouched) {
                true => weights.fill(1),
                // …and the rule that stood between the two.
                false => {
                    weights[heir] = weights[heir]
                        .saturating_add(gone)
                        .saturating_add(u32::from(how == Split::Beside))
                }
            }
            weights[at] = 0;
        });
        let closed = self.close_in_the_tree(id);
        self.mend();
        closed
    }

    fn close_in_the_tree(&mut self, id: WindowId) -> bool {
        fn go(node: &mut Node, id: WindowId) -> bool {
            let Node::Split { first, second, .. } = node else {
                return false;
            };
            if **first == Node::Window(id) {
                *node = (**second).clone();
                return true;
            }
            if **second == Node::Window(id) {
                *node = (**first).clone();
                return true;
            }
            go(first, id) || go(second, id)
        }
        go(&mut self.root, id)
    }

    /// The window that takes `id`'s place when it closes: the window
    /// before it in its row or column, or the next one when it is the
    /// first — vim's choice where a new window opens after the one it was
    /// split from, as it does here (`splitbelow`, `splitright`; measured
    /// in nvim). A neighbour split the other way answers its window
    /// touching `id`. `None` for the last window.
    pub fn heir(&self, id: WindowId) -> Option<WindowId> {
        let row = self.row_nodes(id);
        let at = row.iter().position(|node| **node == Node::Window(id))?;
        let heir = *row.get(heir_in_a_row(at, row.len()))?;
        Some(match at {
            0 => first_leaf(heir),
            _ => last_leaf(heir),
        })
    }

    /// The nodes of the row or column `id` stands in, in order: a run of
    /// splits the same way is one row, as vim's frames and helix's
    /// containers are. Empty when `id` is the only window.
    fn row_nodes(&self, id: WindowId) -> Vec<&Node> {
        fn path<'a>(node: &'a Node, id: WindowId, out: &mut Vec<&'a Node>) -> bool {
            match node {
                Node::Window(w) => *w == id,
                Node::Split { first, second, .. } => {
                    out.push(node);
                    if path(first, id, out) || path(second, id, out) {
                        return true;
                    }
                    out.pop();
                    false
                }
            }
        }
        let mut above = Vec::new();
        if !path(&self.root, id, &mut above) {
            return Vec::new();
        }
        let Some(lie) = above.last().and_then(|node| lie_of(node)) else {
            return Vec::new();
        };
        let Some(top) = above
            .iter()
            .rev()
            .take_while(|node| lie_of(node) == Some(lie))
            .last()
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        children(top, lie, &mut out);
        out
    }

    /// The tree written out first-half-first: a split, then its two halves.
    /// What a session keeps; [`Self::split_on`] read along the same order
    /// builds it again.
    pub fn steps(&self) -> Vec<Step> {
        fn walk(node: &Node, out: &mut Vec<Step>) {
            match node {
                Node::Window(id) => out.push(Step::Window(*id)),
                Node::Split {
                    how,
                    rtl,
                    first,
                    second,
                    ..
                } => {
                    out.push(Step::Split(*how, *rtl));
                    walk(first, out);
                    walk(second, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, &mut out);
        out
    }

    /// Keep `id` alone. `false` when `id` is no window.
    pub fn only(&mut self, id: WindowId) -> bool {
        if !self.has(id) {
            return false;
        }
        self.root = Node::Window(id);
        self.zoomed = None;
        true
    }

    /// **helix's `C-w t` (`transpose_view`)**: the split `id` is a half of
    /// turns over the diagonal from the top left, beside to below and below
    /// to beside. **What is on the left goes on top**, and what is on top
    /// to the left, whichever half of the split it is: a beside split laid
    /// out from the right (a session may still hold one) has its halves
    /// trade order as it turns, or its left window would go to the bottom.
    /// `false` when `id` is no half of a split.
    ///
    /// **The two halves keep their weights**: a half that carried a row on
    /// stands in the turned split with the sum of what it holds, and one
    /// that now carries the turned row on shares its own weight out among
    /// what it holds ([`Self::mend`]).
    pub fn transpose(&mut self, id: WindowId) -> bool {
        fn go(node: &mut Node, id: WindowId) -> bool {
            let Node::Split {
                how,
                rtl,
                first,
                second,
                shares,
            } = node
            else {
                return false;
            };
            if matches!(**first, Node::Window(w) if w == id)
                || matches!(**second, Node::Window(w) if w == id)
            {
                if *how == Split::Beside && *rtl {
                    std::mem::swap(first, second);
                    *shares = (shares.1, shares.0);
                }
                *how = match how {
                    Split::Beside => Split::Below,
                    Split::Below => Split::Beside,
                };
                *rtl = false;
                return true;
            }
            go(first, id) || go(second, id)
        }
        let turned = go(&mut self.root, id);
        if turned {
            self.zoomed = None;
            self.mend();
        }
        turned
    }

    /// **helix's `C-w H` `J` `K` `L` (`swap_view_*`)**: two windows trade
    /// places, each keeping its id, so the one that was live still is.
    pub fn swap(&mut self, a: WindowId, b: WindowId) -> bool {
        fn go(node: &mut Node, a: WindowId, b: WindowId) {
            match node {
                Node::Window(w) if *w == a => *w = b,
                Node::Window(w) if *w == b => *w = a,
                Node::Window(_) => {}
                Node::Split { first, second, .. } => {
                    go(first, a, b);
                    go(second, a, b);
                }
            }
        }
        if a == b || !self.has(a) || !self.has(b) {
            return false;
        }
        go(&mut self.root, a, b);
        self.zoomed = None;
        true
    }

    /// **The row or column `id` stands in**, as vim's `C-w x` `r` `R` read
    /// it: the windows and splits lined up the same way as `id` and its
    /// sibling, in order; `None` marks one that is itself split the other
    /// way. Empty when `id` is the only window.
    pub fn row_of(&self, id: WindowId) -> Vec<Option<WindowId>> {
        self.row_nodes(id)
            .into_iter()
            .map(|node| match node {
                Node::Window(w) => Some(*w),
                Node::Split { .. } => None,
            })
            .collect()
    }

    /// **vim's `C-w x`**: `id` trades places with the next window of its
    /// row (the one before, when it is the last), or with the `nth` (from 1).
    /// Answers the other window; `None` when that is a split or not there.
    pub fn exchange(&mut self, id: WindowId, nth: Option<usize>) -> Option<WindowId> {
        let row = self.row_of(id);
        let at = row.iter().position(|w| *w == Some(id))?;
        let other = match nth {
            Some(n) => *row.get(n.checked_sub(1)?)?,
            None => *row
                .get(at + 1)
                .or_else(|| at.checked_sub(1).and_then(|i| row.get(i)))?,
        }?;
        self.swap(id, other).then_some(other)
    }

    /// **vim's `C-w r` (`forward`) and `C-w R`**: the windows of `id`'s row
    /// each move one place on, the last coming round to the first. `false`
    /// when one of them is itself split (vim's E443) or there is no row.
    pub fn rotate(&mut self, id: WindowId, forward: bool) -> bool {
        self.rotate_by(id, forward, 1)
    }

    /// [`Self::rotate`] `times` places at once.
    pub fn rotate_by(&mut self, id: WindowId, forward: bool, times: usize) -> bool {
        let row = self.row_of(id);
        let Some(row) = row.into_iter().collect::<Option<Vec<_>>>() else {
            return false;
        };
        if row.len() < 2 {
            return false;
        }
        let mut moved = row.clone();
        let times = times % row.len();
        match forward {
            true => moved.rotate_right(times),
            false => moved.rotate_left(times),
        }
        fn go(node: &mut Node, from: &[WindowId], to: &[WindowId]) {
            match node {
                Node::Window(w) => {
                    if let Some(i) = from.iter().position(|f| f == w) {
                        *w = to[i];
                    }
                }
                Node::Split { first, second, .. } => {
                    go(first, from, to);
                    go(second, from, to);
                }
            }
        }
        go(&mut self.root, &row, &moved);
        self.zoomed = None;
        true
    }

    /// **vim's `C-w H` `J` `K` `L`**: `id` leaves its place and takes the
    /// whole of that edge of the screen, the rest keeping the other half.
    /// `rtl` makes the new beside split one laid out from the right, as on
    /// a 縱書 page, where the second half is the left one; the window lands
    /// on the edge asked for either way. `false` when `id` is the only
    /// window. The split at the root is a new one, equal.
    pub fn to_edge(&mut self, id: WindowId, edge: Direction, rtl: bool) -> bool {
        if self.len() < 2 || !self.close(id) {
            return false;
        }
        let rest = Box::new(self.root.clone());
        let one = Box::new(Node::Window(id));
        let beside = |first, second| Node::Split {
            how: Split::Beside,
            rtl,
            first,
            second,
            shares: (1, 1),
        };
        let below = |first, second| Node::Split {
            how: Split::Below,
            rtl: false,
            first,
            second,
            shares: (1, 1),
        };
        self.root = match (edge, rtl) {
            (Direction::Left, false) | (Direction::Right, true) => beside(one, rest),
            (Direction::Right, false) | (Direction::Left, true) => beside(rest, one),
            (Direction::Up, _) => below(one, rest),
            (Direction::Down, _) => below(rest, one),
        };
        // The window takes half of the screen and the rest keep their
        // shares of the other half; rows nobody sized are one equal row.
        self.mend();
        true
    }

    /// The windows laid into `area`, with the rules between them. The
    /// windows of a row or column share its room, less the rules, in
    /// proportion to their weights — equally until one is sized, as vim's
    /// (`equalalways`) and helix's do; what does not divide goes to the
    /// last, and none is under its floor while the row has the room for
    /// every floor ([`parts`]). A **beside** row opened from the right is
    /// laid out from the
    /// right, as a 縱書 page reads — each split by its own order, never by
    /// the page the keys are on now.
    ///
    /// **Only a beside split has a rule.** Every window's area ends in its
    /// own status line, so in a stack the upper window's line is the
    /// boundary, as in helix and vim: a rule there would be a second one.
    ///
    /// **A zoomed window has the whole of `area`** and the others none: an
    /// empty area each, in their places in tree order, and no rule.
    pub fn place(&self, area: Area) -> (Vec<Placed>, Vec<Rule>) {
        if let Some(zoomed) = self.zoomed() {
            let placed = self
                .leaves()
                .into_iter()
                .map(|id| Placed {
                    id,
                    area: match id == zoomed {
                        true => area,
                        false => Area::new(area.x, area.y, 0, 0),
                    },
                })
                .collect();
            return (placed, Vec::new());
        }
        let (placed, rules, _) = self.lay(area);
        (placed, rules)
    }

    /// **Where a stack is taken hold of**: for each window with another
    /// under it in its column, the last row of its place — its status
    /// line, or the status lines of what stands side by side in it. `how`
    /// is [`Split::Below`], `first` and `second` the windows either side
    /// as a [`Rule`]'s are. None while a window is zoomed.
    pub fn stack_edges(&self, area: Area) -> Vec<Rule> {
        match self.zoomed() {
            Some(_) => Vec::new(),
            None => self.lay(area).2,
        }
    }

    /// The tree laid into `area` whatever is zoomed: every window, the
    /// rules of the beside rows, and the edges inside the stacks.
    fn lay(&self, area: Area) -> (Vec<Placed>, Vec<Rule>, Vec<Rule>) {
        fn go(
            node: &Node,
            area: Area,
            out: &mut Vec<Placed>,
            rules: &mut Vec<Rule>,
            edges: &mut Vec<Rule>,
        ) {
            let Some(lie) = lie_of(node) else {
                if let Node::Window(id) = node {
                    out.push(Placed { id: *id, area });
                }
                return;
            };
            let mut row = Vec::new();
            children(node, lie, &mut row);
            let parts = laid(node, lie, area);
            for (i, (child, (part, edge))) in row.iter().zip(parts).enumerate() {
                go(child, part, out, rules, edges);
                let Some(next) = row.get(i + 1) else {
                    continue;
                };
                let edge = Rule {
                    area: edge,
                    how: lie.0,
                    first: last_leaf(child),
                    second: first_leaf(next),
                };
                match lie.0 {
                    Split::Beside => rules.push(edge),
                    Split::Below if part.height > 0 => edges.push(edge),
                    Split::Below => {}
                }
            }
        }
        let (mut out, mut rules, mut edges) = (Vec::new(), Vec::new(), Vec::new());
        go(&self.root, area, &mut out, &mut rules, &mut edges);
        (out, rules, edges)
    }

    /// The window in `direction` from `id` on a screen laid out as `area`:
    /// the one whose area the step from `id`'s edge lands in, nearest to the
    /// middle of that edge. `None` at the screen's edge. Read from the
    /// tree, so a zoomed window still has its neighbours.
    pub fn neighbour(&self, id: WindowId, direction: Direction, area: Area) -> Option<WindowId> {
        let (placed, _, _) = self.lay(area);
        let me = placed.iter().find(|p| p.id == id)?.area;
        let (x, y) = match direction {
            Direction::Left => (me.x.checked_sub(2)?, me.y + me.height / 2),
            Direction::Right => (me.x + me.width + 1, me.y + me.height / 2),
            Direction::Up => (me.x + me.width / 2, me.y.checked_sub(1)?),
            Direction::Down => (me.x + me.width / 2, me.y + me.height),
        };
        placed
            .iter()
            .find(|p| p.id != id && p.area.contains(x, y))
            .map(|p| p.id)
    }

    /// **Zoom**: `id` laid over the whole area, the others not drawn, the
    /// tree and every weight as they were. `false` with one window, which
    /// has the whole area already, and for no window.
    pub fn zoom(&mut self, id: WindowId) -> bool {
        if self.len() < 2 || !self.has(id) {
            return false;
        }
        self.zoomed = Some(id);
        true
    }

    /// **A split taken back**: the layout as `kept` had it before a window
    /// was opened and closed again, every weight and the zoom. Ids go on
    /// from where they are, so the window that went is never named again.
    /// `false`, and nothing changed, when the windows are not `kept`'s.
    pub fn put_back(&mut self, kept: Windows) -> bool {
        if kept.leaves() != self.leaves() {
            return false;
        }
        let next = self.next.max(kept.next);
        *self = Windows { next, ..kept };
        true
    }

    /// Lay every window out again. `false` when none was zoomed.
    pub fn unzoom(&mut self) -> bool {
        self.zoomed.take().is_some()
    }

    /// The window zoomed, while it is one.
    pub fn zoomed(&self) -> Option<WindowId> {
        self.zoomed.filter(|&id| self.has(id))
    }

    /// **Set the width (`along` [`Split::Beside`]) or the height
    /// ([`Split::Below`]) of `id`'s place** in the nearest row lying that
    /// way round it: for a window in a column a width is the column's, as
    /// in vim. The next window of the row pays or is paid, the one before
    /// for the last (measured in nvim); it is taken no smaller than its
    /// floor, and no window further along is pushed. [`Size::Most`] leaves
    /// every other one of the row at its floor.
    ///
    /// **The row's cells are read, changed and written back as its
    /// weights**, so the change is exact to the cell, and the row comes
    /// back to these cells whenever `area` comes back to this size. **A
    /// size the window already has writes nothing**: a row nobody sized is
    /// still one, and shares that a small `area` is holding at the floors
    /// are still the row's, and a zoom is left on. `false`, and a zoom left
    /// on, when no row lies that way round `id`.
    pub fn resize(&mut self, id: WindowId, along: Split, size: Size, area: Area) -> bool {
        let holds = |node: &Node| lie_of(node).is_some_and(|lie| lie.0 == along) && has(node, id);
        // The innermost such row is the last one met on the way down.
        let mut rows = 0;
        self.each_row(area, &mut |node, _| {
            rows += usize::from(holds(node));
            false
        });
        let mut met = 0;
        let mut changed = false;
        let done = self.each_row(area, &mut |node, area| {
            met += usize::from(holds(node));
            if met < rows || !holds(node) {
                return false;
            }
            let mut row = Row::of(node, area);
            let Some(me) = row.kids.iter().position(|kid| kid.contains(&id)) else {
                return false;
            };
            let was = row.cells.clone();
            let other = match me + 1 < row.cells.len() {
                true => me + 1,
                false => me.saturating_sub(1),
            };
            match size {
                Size::To(cells) => row.trade(me, other, cells),
                Size::By(cells) => {
                    let to = (i64::from(row.cells[me]) + i64::from(cells)).clamp(0, 0xffff);
                    row.trade(me, other, to as u16)
                }
                Size::Most => row.most(me),
            }
            changed = row.cells != was;
            if changed {
                row.write(node);
            }
            true
        });
        if changed {
            self.zoomed = None;
            self.mend();
        }
        done
    }

    /// **Move the edge between two windows to cell `to`** — a column for a
    /// rule, a row for a stack's edge — as a drag of it does. `how`,
    /// `first` and `second` are the [`Rule`]'s: the edge belongs to the row
    /// that made it, so the rule beside a column moves the whole column.
    /// Only the two places either side change, each no smaller than its
    /// floor. `false`, and nothing written, when there is no such edge or
    /// it stays where it is.
    pub fn drag(
        &mut self,
        (how, first, second): (Split, WindowId, WindowId),
        to: u16,
        area: Area,
    ) -> bool {
        let mut moved = false;
        self.each_row(area, &mut |node, area| {
            let mut row = Row::of(node, area);
            let Some(at) = row.edge(how, first, second) else {
                return false;
            };
            let part = row.parts[at];
            let cells = match (how, row.lie.1) {
                (Split::Beside, false) => to.saturating_sub(part.x),
                (Split::Beside, true) => (part.x + part.width).saturating_sub(to + 1),
                (Split::Below, _) => (to + 1).saturating_sub(part.y),
            };
            let was = row.cells[at];
            row.trade(at, at + 1, cells);
            moved = row.cells[at] != was;
            if moved {
                row.write(node);
            }
            true
        });
        if moved {
            self.zoomed = None;
            self.mend();
        }
        moved
    }

    /// **Every row shared equally again** (`C-w =`).
    pub fn equalise(&mut self) {
        fn go(node: &mut Node) {
            if let Node::Split {
                first,
                second,
                shares,
                ..
            } = node
            {
                *shares = (1, 1);
                go(first);
                go(second);
            }
        }
        self.zoomed = None;
        go(&mut self.root);
        self.mend();
    }

    /// The row an edge belongs to shared equally again, as a double click
    /// on the edge asks. `false` when there is no such edge.
    pub fn equalise_row(&mut self, (how, first, second): (Split, WindowId, WindowId)) -> bool {
        let found = self.each_row(Area::default(), &mut |node, area| {
            let mut row = Row::of(node, area);
            if row.edge(how, first, second).is_none() {
                return false;
            }
            row.cells.fill(1);
            row.write(node);
            true
        });
        if found {
            self.zoomed = None;
            self.mend();
        }
        found
    }

    /// The two weights of each split, in the order [`Self::steps`] names
    /// the splits: what a session keeps beside the tree. `None` for a split
    /// of a row shared equally, which has nothing to keep.
    pub fn shares(&self) -> Vec<Option<(u32, u32)>> {
        fn walk(node: &Node, top: bool, plain: bool, out: &mut Vec<Option<(u32, u32)>>) {
            let Node::Split {
                first,
                second,
                shares,
                ..
            } = node
            else {
                return;
            };
            let lie = lie_of(node);
            let plain = match top {
                true => all_alike(&weights(node, lie.unwrap_or((Split::Below, false)))),
                false => plain,
            };
            out.push((!plain).then_some(*shares));
            walk(first, lie_of(first) != lie, plain, out);
            walk(second, lie_of(second) != lie, plain, out);
        }
        let mut out = Vec::new();
        walk(&self.root, true, true, &mut out);
        out
    }

    /// Take back what [`Self::shares`] gave, for a tree of the same shape:
    /// a split with no weights kept is one of an equal row. `false`, and
    /// nothing changed, when there is not one entry a split.
    pub fn set_shares(&mut self, kept: &[Option<(u32, u32)>]) -> bool {
        fn count(node: &Node) -> usize {
            match node {
                Node::Window(_) => 0,
                Node::Split { first, second, .. } => 1 + count(first) + count(second),
            }
        }
        fn go(node: &mut Node, kept: &mut impl Iterator<Item = Option<(u32, u32)>>) {
            if let Node::Split {
                first,
                second,
                shares,
                ..
            } = node
            {
                let (a, b) = kept.next().flatten().unwrap_or((1, 1));
                *shares = (a.max(1), b.max(1));
                go(first, kept);
                go(second, kept);
            }
        }
        if count(&self.root) != kept.len() {
            return false;
        }
        go(&mut self.root, &mut kept.iter().copied());
        self.mend();
        true
    }

    /// The weights of the row `id` is a window of, in order, and where
    /// `id` stands in it. Empty when it is the only window.
    fn row_weights(&self, id: WindowId) -> (Vec<u32>, usize) {
        let mut found = (Vec::new(), 0);
        self.clone()
            .edit_row_of(id, |weights, at, _| found = (weights.to_vec(), at));
        found
    }

    /// Hand the weights of the row `id` is a window of to `edit`, with
    /// where `id` stands in it and how the row lies, and write back what
    /// it leaves.
    fn edit_row_of(&mut self, id: WindowId, edit: impl FnOnce(&mut [u32], usize, Split)) {
        let mut edit = Some(edit);
        self.each_row(Area::default(), &mut |node, _| {
            let Some(lie) = lie_of(node) else {
                return false;
            };
            let mut row = Vec::new();
            children(node, lie, &mut row);
            let Some(at) = row.iter().position(|kid| **kid == Node::Window(id)) else {
                return false;
            };
            let mut found = weights(node, lie);
            if let Some(edit) = edit.take() {
                edit(&mut found, at, lie.0);
            }
            assign(node, lie, &mut found.into_iter());
            true
        });
    }

    /// Call `visit` with each row — the split a run of splits lying alike
    /// starts at — and the area it is laid into, outer rows first, until
    /// one answers `true`. `true` when one did.
    fn each_row(&mut self, area: Area, visit: &mut dyn FnMut(&mut Node, Area) -> bool) -> bool {
        fn go(node: &mut Node, area: Area, visit: &mut dyn FnMut(&mut Node, Area) -> bool) -> bool {
            let Some(lie) = lie_of(node) else {
                return false;
            };
            if visit(node, area) {
                return true;
            }
            let parts: Vec<Area> = laid(node, lie, area)
                .into_iter()
                .map(|(part, _)| part)
                .collect();
            under(node, lie, &mut parts.into_iter(), visit)
        }
        fn under(
            node: &mut Node,
            lie: (Split, bool),
            parts: &mut impl Iterator<Item = Area>,
            visit: &mut dyn FnMut(&mut Node, Area) -> bool,
        ) -> bool {
            let Node::Split { first, second, .. } = node else {
                return false;
            };
            for half in [first, second] {
                let done = match lie_of(half) == Some(lie) {
                    true => under(half, lie, parts, visit),
                    false => go(half, parts.next().unwrap_or_default(), visit),
                };
                if done {
                    return true;
                }
            }
            false
        }
        go(&mut self.root, area, visit)
    }

    /// **Put the weights in order after the tree changed shape.** A half
    /// that carries a row on must weigh the sum of what it holds; where it
    /// does not, a row has just been joined to the one round it — a split
    /// turned, a column closed down to the row inside it, a window moved to
    /// an edge, a session's tree read back — and **what it holds shares the
    /// weight it had**, so no window outside it moves. Rows nobody sized join as one equal row.
    /// A row joined is written in its lowest terms, and any equal row as
    /// ones, which is how a row nobody sized is known.
    fn mend(&mut self) {
        /// Each weight of the row under `node` as a fraction of the row,
        /// `scale` being what the halves above have shared out so far.
        /// `plain`: every weight met is 1, a joined half's own included.
        fn gather(
            node: &Node,
            lie: (Split, bool),
            scale: (u128, u128),
            out: &mut Vec<(u128, u128)>,
            joined: &mut bool,
            plain: &mut bool,
        ) -> Option<()> {
            let Node::Split {
                first,
                second,
                shares,
                ..
            } = node
            else {
                return Some(());
            };
            for (half, weight) in [(first, shares.0), (second, shares.1)] {
                let weight = u128::from(weight);
                match &**half {
                    Node::Split { shares: inner, .. } if lie_of(half) == Some(lie) => {
                        let held = (u128::from(inner.0) + u128::from(inner.1)).max(1);
                        let scale = match held == weight {
                            true => scale,
                            false => {
                                *joined = true;
                                *plain &= weight == 1;
                                // Weights are cells where a row was sized,
                                // and the rules that stood inside the half
                                // are the row's own now.
                                let count = weights(half, lie).len() as u128;
                                let rules = match lie.0 {
                                    Split::Beside => count.saturating_sub(1),
                                    Split::Below => 0,
                                };
                                let weight = match weight > rules + count {
                                    true => weight - rules,
                                    false => weight,
                                };
                                (scale.0.checked_mul(weight)?, scale.1.checked_mul(held)?)
                            }
                        };
                        gather(half, lie, scale, out, joined, plain)?;
                    }
                    _ => {
                        *plain &= weight == 1;
                        out.push((scale.0.checked_mul(weight)?, scale.1));
                    }
                }
            }
            Some(())
        }
        /// The fractions over one denominator, as whole numbers.
        fn whole(parts: &[(u128, u128)]) -> Option<Vec<u128>> {
            let over = parts.iter().try_fold(1u128, |over, &(_, den)| {
                (over / gcd(over, den)).checked_mul(den)
            })?;
            parts
                .iter()
                .map(|&(num, den)| num.checked_mul(over / den))
                .collect()
        }
        fn gcd(a: u128, b: u128) -> u128 {
            match b {
                0 => a.max(1),
                _ => gcd(b, a % b),
            }
        }
        fn go(node: &mut Node) {
            let Some(lie) = lie_of(node) else {
                return;
            };
            let (mut parts, mut joined, mut plain) = (Vec::new(), false, true);
            let fair = gather(node, lie, (1, 1), &mut parts, &mut joined, &mut plain)
                .and_then(|()| whole(&parts))
                .filter(|_| !(joined && plain));
            let count = parts.len();
            let mut found = fair.unwrap_or_else(|| vec![1; count]);
            let alike = found.windows(2).all(|pair| pair[0] == pair[1]);
            let by = match (alike, joined) {
                (true, _) => found.first().copied().unwrap_or(1).max(1),
                (false, true) => found.iter().fold(0, |by, &w| gcd(w, by)),
                (false, false) => 1,
            };
            // Kept small enough that a sum of them is far inside a `u32`.
            let most = found.iter().copied().max().unwrap_or(1);
            let cut = (most / by).div_ceil(1 << 20).max(1);
            for weight in &mut found {
                *weight = (*weight / by / cut).max(1);
            }
            assign(node, lie, &mut found.into_iter().map(|w| w as u32));
            each_child(node, lie, &mut go);
        }
        /// The halves under a row that are no part of it.
        fn each_child(node: &mut Node, lie: (Split, bool), visit: &mut dyn FnMut(&mut Node)) {
            let Node::Split { first, second, .. } = node else {
                return;
            };
            for half in [first, second] {
                match lie_of(half) == Some(lie) {
                    true => each_child(half, lie, visit),
                    false => visit(half),
                }
            }
        }
        go(&mut self.root);
    }
}

/// **What a split and a close do to a row sized by hand.** `untouched`:
/// every window of the row has the same share, so nobody sized it. As it
/// stands a row keeps its sizes: a split halves only the window split, a
/// close gives the room to the window's heir, and an untouched row stays
/// equal. Answering `true` whatever the row is shares it out equally on
/// every split and close instead, as vim's `equalalways` does.
fn shares_equally(untouched: bool) -> bool {
    untouched
}

/// Which place of a row of `len` takes the room of the one closed at
/// `at`: the one before, the one after for the first.
fn heir_in_a_row(at: usize, len: usize) -> usize {
    match at.checked_sub(1) {
        Some(before) => before,
        None => 1.min(len.saturating_sub(1)),
    }
}

fn all_alike(weights: &[u32]) -> bool {
    weights.windows(2).all(|pair| pair[0] == pair[1])
}

/// One row with its cells, as a resize reads it and writes it back.
struct Row {
    lie: (Split, bool),
    /// The windows under each child, in order.
    kids: Vec<Vec<WindowId>>,
    parts: Vec<Area>,
    /// Each child's length along the row, and the least it may have.
    cells: Vec<u16>,
    least: Vec<u16>,
}

impl Row {
    /// The row starting at `node`, laid into `area`. `node` is a split.
    fn of(node: &Node, area: Area) -> Row {
        let lie = lie_of(node).unwrap_or((Split::Below, false));
        let mut row = Vec::new();
        children(node, lie, &mut row);
        let parts: Vec<Area> = laid(node, lie, area)
            .into_iter()
            .map(|(part, _)| part)
            .collect();
        Row {
            lie,
            kids: row
                .iter()
                .map(|kid| {
                    let mut under = Vec::new();
                    leaves_of(kid, &mut under);
                    under
                })
                .collect(),
            cells: parts
                .iter()
                .map(|part| match lie.0 {
                    Split::Below => part.height,
                    Split::Beside => part.width,
                })
                .collect(),
            least: leasts(node, lie),
            parts,
        }
    }

    /// Where the edge between `first` and `second` is in this row: the
    /// child it comes after.
    fn edge(&self, how: Split, first: WindowId, second: WindowId) -> Option<usize> {
        if self.lie.0 != how {
            return None;
        }
        self.kids
            .windows(2)
            .position(|pair| pair[0].last() == Some(&first) && pair[1].first() == Some(&second))
    }

    /// Child `at` takes `cells`, as near as the floors allow, and `other`
    /// pays or is paid the difference.
    fn trade(&mut self, at: usize, other: usize, cells: u16) {
        if at == other {
            return;
        }
        let (mine, theirs) = (self.cells[at], self.cells[other]);
        let low = mine.min(self.least[at]);
        let high = mine + theirs.saturating_sub(self.least[other]);
        let cells = cells.clamp(low, high);
        self.cells[other] = theirs + mine - cells;
        self.cells[at] = cells;
    }

    /// Child `at` takes all but the floors of the others.
    fn most(&mut self, at: usize) {
        let room: u16 = self.cells.iter().sum();
        for (i, cells) in self.cells.iter_mut().enumerate() {
            if i != at {
                *cells = (*cells).min(self.least[i]);
            }
        }
        let others: u16 = self.cells.iter().sum::<u16>() - self.cells[at];
        self.cells[at] = room - others;
    }

    /// The cells written into the tree as the row's weights.
    fn write(&self, node: &mut Node) {
        let mut cells = self.cells.iter().map(|&cells| u32::from(cells.max(1)));
        assign(node, self.lie, &mut cells);
    }
}

/// How a split lies, and whether from the right: a run of splits that lie
/// alike is one row.
fn lie_of(node: &Node) -> Option<(Split, bool)> {
    match node {
        Node::Split { how, rtl, .. } => Some((*how, *rtl)),
        Node::Window(_) => None,
    }
}

/// The halves under `node` that lie `lie`, a run of such splits read as one
/// row.
fn children<'a>(node: &'a Node, lie: (Split, bool), out: &mut Vec<&'a Node>) {
    match node {
        Node::Split { first, second, .. } if lie_of(node) == Some(lie) => {
            children(first, lie, out);
            children(second, lie, out);
        }
        _ => out.push(node),
    }
}

/// The weights of the row starting at `node`, one for each of
/// [`children`]'s.
fn weights(node: &Node, lie: (Split, bool)) -> Vec<u32> {
    fn walk(node: &Node, lie: (Split, bool), out: &mut Vec<u32>) {
        let Node::Split {
            first,
            second,
            shares,
            ..
        } = node
        else {
            return;
        };
        for (half, weight) in [(first, shares.0), (second, shares.1)] {
            match lie_of(half) == Some(lie) {
                true => walk(half, lie, out),
                false => out.push(weight),
            }
        }
    }
    let mut out = Vec::new();
    if lie_of(node) == Some(lie) {
        walk(node, lie, &mut out);
    }
    out
}

/// Write `weights` to the row starting at `node`, in [`children`]'s order,
/// each half that carries the row on taking the sum of what it holds.
/// Answers the sum of the whole.
fn assign(node: &mut Node, lie: (Split, bool), weights: &mut impl Iterator<Item = u32>) -> u32 {
    let Node::Split {
        first,
        second,
        shares,
        ..
    } = node
    else {
        return 0;
    };
    let mut take = |half: &mut Node| match lie_of(half) == Some(lie) {
        true => assign(half, lie, weights),
        false => weights.next().unwrap_or(1),
    };
    *shares = (take(first), take(second));
    shares.0.saturating_add(shares.1)
}

/// The row starting at `node` laid into `area` ([`parts`]).
fn laid(node: &Node, lie: (Split, bool), area: Area) -> Vec<(Area, Area)> {
    parts(lie, area, &weights(node, lie), &leasts(node, lie))
}

/// The least each child of the row starting at `node` may have along it.
fn leasts(node: &Node, lie: (Split, bool)) -> Vec<u16> {
    let mut row = Vec::new();
    children(node, lie, &mut row);
    row.iter().map(|kid| floor(kid, lie.0)).collect()
}

/// **How a row's children share `area`**: each one's part, and the edge
/// after it — the rule's column for a beside row, the part's own last row
/// in a stack ([`lengths`]).
fn parts(
    (how, rtl): (Split, bool),
    area: Area,
    weights: &[u32],
    least: &[u16],
) -> Vec<(Area, Area)> {
    let n = weights.len() as u16;
    let length = match how {
        Split::Below => area.height,
        Split::Beside => area.width,
    };
    let gap = u16::from(how == Split::Beside);
    let room = length.saturating_sub(n.saturating_sub(1) * gap);
    let mut from = 0u16;
    lengths(room, weights, least)
        .into_iter()
        .map(|size| {
            let laid = match how {
                Split::Below => (
                    Area::new(area.x, area.y + from, area.width, size),
                    Area::new(
                        area.x,
                        (area.y + from + size).saturating_sub(1),
                        area.width,
                        1,
                    ),
                ),
                Split::Beside => {
                    let x = match rtl {
                        true => area.x + length.saturating_sub(from + size),
                        false => area.x + from,
                    };
                    let rule_x = match rtl {
                        true => x.saturating_sub(1),
                        false => x + size,
                    };
                    (
                        Area::new(x, area.y, size, area.height),
                        Area::new(rule_x, area.y, 1, area.height),
                    )
                }
            };
            from = (from + size + gap).min(length);
            laid
        })
        .collect()
}

/// **The length each child of a row has of `room`**, the row's length
/// less its rules. Each has its weight's share, and what does not divide
/// goes to the last.
///
/// **No child is under its floor while the room has every floor in it**:
/// one whose share falls short is given its floor, out of what the others
/// have over theirs and in proportion to it. The weights are left as they
/// are, so the shares are back when the room is. A room with not every
/// floor in it is shared equally, the floors no longer to be had.
fn lengths(room: u16, weights: &[u32], least: &[u16]) -> Vec<u16> {
    let shared = |weights: &[u32]| -> Vec<u16> {
        let whole: u64 = weights.iter().map(|&w| u64::from(w)).sum::<u64>().max(1);
        let mut left = room;
        let mut sizes: Vec<u16> = weights
            .iter()
            .map(|&weight| {
                let size = (u64::from(room) * u64::from(weight) / whole) as u16;
                left = left.saturating_sub(size);
                size
            })
            .collect();
        if let Some(last) = sizes.last_mut() {
            *last += left;
        }
        sizes
    };
    let mut sizes = shared(weights);
    let short = |sizes: &[u16]| sizes.iter().zip(least).any(|(size, least)| size < least);
    if !short(&sizes) {
        return sizes;
    }
    if least.iter().map(|&l| u32::from(l)).sum::<u32>() > u32::from(room) {
        return shared(&vec![1; weights.len()]);
    }
    let spare = |sizes: &[u16]| -> Vec<u32> {
        sizes
            .iter()
            .zip(least)
            .map(|(&size, &least)| u32::from(size.saturating_sub(least)))
            .collect()
    };
    let mut need = 0u32;
    for (size, &least) in sizes.iter_mut().zip(least) {
        need += u32::from(least.saturating_sub(*size));
        *size = (*size).max(least);
    }
    let over = spare(&sizes);
    let whole: u32 = over.iter().sum::<u32>().max(1);
    let mut taken = 0u32;
    for (size, &over) in sizes.iter_mut().zip(&over) {
        let take = (u64::from(need) * u64::from(over) / u64::from(whole)) as u32;
        *size -= take as u16;
        taken += take;
    }
    // What the shares left over, a cell each from the last one back.
    let mut owed = need.saturating_sub(taken);
    while owed > 0 {
        let before = owed;
        for (size, &least) in sizes.iter_mut().zip(least).rev() {
            if owed > 0 && *size > least {
                *size -= 1;
                owed -= 1;
            }
        }
        if owed == before {
            break;
        }
    }
    sizes
}

/// The least `node` may have along `along`: a window's floor, the sum of
/// what stands in a row lying that way with its rules, the most of what
/// lies across.
fn floor(node: &Node, along: Split) -> u16 {
    match node {
        Node::Window(_) => match along {
            Split::Beside => FLOORS.columns,
            Split::Below => FLOORS.rows,
        },
        Node::Split {
            how, first, second, ..
        } => {
            let (a, b) = (floor(first, along), floor(second, along));
            match *how == along {
                true => a
                    .saturating_add(b)
                    .saturating_add(u16::from(along == Split::Beside)),
                false => a.max(b),
            }
        }
    }
}

fn has(node: &Node, id: WindowId) -> bool {
    match node {
        Node::Window(w) => *w == id,
        Node::Split { first, second, .. } => has(first, id) || has(second, id),
    }
}

fn leaves_of(node: &Node, out: &mut Vec<WindowId>) {
    match node {
        Node::Window(id) => out.push(*id),
        Node::Split { first, second, .. } => {
            leaves_of(first, out);
            leaves_of(second, out);
        }
    }
}

fn first_leaf(node: &Node) -> WindowId {
    match node {
        Node::Window(id) => *id,
        Node::Split { first, .. } => first_leaf(first),
    }
}

fn last_leaf(node: &Node) -> WindowId {
    match node {
        Node::Window(id) => *id,
        Node::Split { second, .. } => last_leaf(second),
    }
}

/// One node of the tree in [`Windows::steps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A split, and whether it is laid out from the right.
    Split(Split, bool),
    Window(WindowId),
}

/// A step from one window to the next on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// vim's `C-w x` `r` `R` `H` `J` `K` `L`, each as nvim did it
    /// (`winlayout()` before and after) on three windows
    /// stacked, and on one of them split beside.
    #[test]
    fn a_row_exchanges_rotates_and_a_window_goes_to_an_edge() {
        let three = || {
            let mut w = Windows::one();
            w.split(1, Split::Below);
            w.split(2, Split::Below);
            w
        };
        assert_eq!(three().row_of(2), [Some(1), Some(2), Some(3)]);
        let mut w = three();
        assert_eq!(w.exchange(1, None), Some(2));
        assert_eq!(w.leaves(), [2, 1, 3]);
        let mut w = three();
        assert_eq!(
            w.exchange(3, None),
            Some(2),
            "the last trades with the one before"
        );
        assert_eq!(w.leaves(), [1, 3, 2]);
        let mut w = three();
        assert_eq!(w.exchange(1, Some(3)), Some(3));
        assert_eq!(w.leaves(), [3, 2, 1]);
        let mut w = three();
        assert!(w.rotate(1, true));
        assert_eq!(w.leaves(), [3, 1, 2]);
        let mut w = three();
        assert!(w.rotate(1, false));
        assert_eq!(w.leaves(), [2, 3, 1]);
        // The middle one split beside: it is no window of the column.
        let mut w = three();
        w.split(2, Split::Beside);
        assert_eq!(w.row_of(1), [Some(1), None, Some(3)]);
        assert!(!w.rotate(1, true), "E443");
        assert_eq!(w.exchange(1, None), None);
        assert_eq!(w.row_of(4), [Some(2), Some(4)]);
        assert_eq!(w.exchange(4, None), Some(2));
        assert_eq!(w.leaves(), [1, 4, 2, 3]);
        // `C-w L`: the whole right edge; `C-w K` the top.
        let mut w = three();
        assert!(w.to_edge(1, Direction::Right, false));
        assert_eq!(
            w.steps(),
            [
                Step::Split(Split::Beside, false),
                Step::Split(Split::Below, false),
                Step::Window(2),
                Step::Window(3),
                Step::Window(1)
            ]
        );
        let mut w = three();
        assert!(w.to_edge(2, Direction::Up, false));
        assert_eq!(w.leaves(), [2, 1, 3]);
        assert!(!Windows::one().to_edge(1, Direction::Up, false));
        assert!(Windows::one().row_of(1).is_empty());
    }

    #[test]
    fn a_split_adds_a_second_half_and_a_close_gives_it_back() {
        let mut w = Windows::one();
        assert_eq!(w.leaves(), [1]);
        let two = w.split(1, Split::Below).unwrap();
        assert_eq!(two, 2);
        assert_eq!(w.leaves(), [1, 2]);
        let three = w.split(2, Split::Beside).unwrap();
        assert_eq!(w.leaves(), [1, 2, 3]);
        assert!(w.close(two));
        assert_eq!(w.leaves(), [1, 3], "the sibling takes the split");
        assert!(w.close(three));
        assert!(!w.close(1), "the last window stays");
        assert_eq!(w.split(9, Split::Below), None);
        let four = w.split(1, Split::Below).unwrap();
        assert_eq!(four, 4, "ids are never reused");
        assert!(w.only(1));
        assert_eq!(w.leaves(), [1]);
    }

    /// **Turned over the diagonal**: the left window goes on top and comes
    /// back to the left, for a beside split laid out from the right too.
    #[test]
    fn a_split_turns_with_its_left_window_on_top() {
        let area = Area::new(0, 0, 81, 25);
        let mut w = Windows::one();
        w.split_on(1, Split::Beside, false, true);
        // Laid out from the right: 2 on the left, 1 on the right.
        assert_eq!(w.neighbour(2, Direction::Right, area), Some(1));
        for _ in 0..3 {
            assert!(w.transpose(1));
            assert_eq!(
                w.neighbour(2, Direction::Down, area),
                Some(1),
                "the left one on top"
            );
            assert!(w.transpose(1));
            assert_eq!(
                w.neighbour(2, Direction::Right, area),
                Some(1),
                "and back on the left"
            );
        }
    }

    #[test]
    fn a_split_turns_and_two_windows_trade_places() {
        let mut w = Windows::one();
        w.split(1, Split::Beside);
        w.split(2, Split::Below);
        let area = Area::new(0, 0, 81, 25);
        // 1 | 2 over 3. Turning 3's split puts 2 beside 3.
        assert!(w.transpose(3));
        assert_eq!(w.neighbour(2, Direction::Right, area), Some(3));
        assert!(
            !Windows::one().transpose(1),
            "one window has no split to turn"
        );
        // Turned back, 3 is below 2 again.
        assert!(w.transpose(3));
        assert_eq!(w.neighbour(2, Direction::Down, area), Some(3));
        assert!(w.transpose(3));
        // 1 and 3 trade places: 3 is on the left now, and the ids stay.
        assert!(w.swap(1, 3));
        assert_eq!(w.leaves(), [3, 2, 1]);
        assert!(!w.swap(1, 1));
        assert!(!w.swap(1, 9));
    }

    #[test]
    fn placing_matches_the_old_two_halves_and_reads_right_to_left_when_opened_so() {
        let mut w = Windows::one();
        w.split(1, Split::Below);
        let (placed, rules) = w.place(Area::new(0, 0, 80, 24));
        // Stacked, the upper window's own status line is the boundary.
        assert_eq!(placed[0].area, Area::new(0, 0, 80, 12));
        assert!(rules.is_empty());
        assert_eq!(placed[1].area, Area::new(0, 12, 80, 12));

        let mut w = Windows::one();
        w.split_on(1, Split::Beside, false, true);
        let (placed, rules) = w.place(Area::new(0, 0, 81, 24));
        assert_eq!(
            placed[0].area,
            Area::new(41, 0, 40, 24),
            "縱書: the first half on the right"
        );
        assert_eq!(rules[0].area, Area::new(40, 0, 1, 24));
        assert_eq!(placed[1].area, Area::new(0, 0, 40, 24));
        assert_eq!(
            w.steps()[0],
            Step::Split(Split::Beside, true),
            "the split keeps its order"
        );
        let mut w = Windows::one();
        w.split(1, Split::Beside);
        let (placed, _) = w.place(Area::new(0, 0, 81, 24));
        assert_eq!(placed[0].area, Area::new(0, 0, 40, 24));
        assert_eq!(placed[1].area, Area::new(41, 0, 40, 24));
        // Below never reads from the right: a column is one column.
        let mut w = Windows::one();
        let two = w.split_on(1, Split::Below, false, true).unwrap();
        w.split(two, Split::Below);
        assert_eq!(w.steps()[0], Step::Split(Split::Below, false));
        assert_eq!(w.row_of(1).len(), 3);
    }

    /// Splits laid out each its own way share a screen: a
    /// preview opened to the right of a window whose row was opened from the
    /// right stays to its right, and the row stays as it was.
    #[test]
    fn each_split_keeps_its_own_order() {
        // 2 opened from the right of 1, then 3 to the right of 2.
        let mut w = Windows::one();
        let two = w.split_on(1, Split::Beside, false, true).unwrap();
        let three = w.split_on(two, Split::Beside, false, false).unwrap();
        let area = Area::new(0, 0, 92, 10);
        let (placed, _) = w.place(area);
        let xs: Vec<_> = placed.iter().map(|p| (p.id, p.area.x)).collect();
        assert_eq!(xs, [(1, 47), (two, 0), (three, 23)]);
        assert_eq!(w.neighbour(two, Direction::Right, area), Some(three));
        assert_eq!(w.neighbour(three, Direction::Right, area), Some(1));
        assert_eq!(w.neighbour(1, Direction::Left, area), Some(three));
        assert_eq!(w.neighbour(two, Direction::Left, area), None);
        // Two rows, not one: 3 is no window of 1's row.
        assert_eq!(w.row_of(1), [Some(1), None]);
        assert_eq!(w.row_of(three), [Some(two), Some(three)]);
    }

    /// A row shares its room equally, however its splits were made, as
    /// nvim's and helix's do: three stacked in 40 rows, three beside
    /// after `C-w L` from a column less two rules.
    #[test]
    fn a_row_shares_its_room_equally() {
        let mut w = Windows::one();
        let two = w.split(1, Split::Below).unwrap();
        w.split(two, Split::Below);
        let (placed, rules) = w.place(Area::new(0, 0, 80, 40));
        let heights: Vec<_> = placed.iter().map(|p| p.area.height).collect();
        assert_eq!(heights, [13, 13, 14]);
        assert!(rules.is_empty());
        assert_eq!(placed[1].area.y, 13);
        assert_eq!(placed[2].area.y, 26);
        // vim's new window goes first: the tree is (3 / 2) / 1.
        let mut w = Windows::one();
        let two = w.split_on(1, Split::Below, true, false).unwrap();
        let three = w.split_on(two, Split::Below, true, false).unwrap();
        assert_eq!(w.leaves(), [three, two, 1]);
        assert_eq!(w.row_of(1), [Some(three), Some(two), Some(1)]);
        assert_eq!(w.heir(two), Some(three), "the middle's goes up");
        assert_eq!(w.heir(1), Some(two), "the last's goes up");
        assert_eq!(w.heir(three), Some(two), "the first's goes below");
        // Three beside, then the first to the right edge: thirds still.
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        w.split(two, Split::Beside);
        assert!(w.to_edge(1, Direction::Right, false));
        let (placed, _) = w.place(Area::new(0, 0, 92, 10));
        let widths: Vec<_> = placed
            .iter()
            .map(|p| (p.id, p.area.x, p.area.width))
            .collect();
        assert_eq!(widths, [(2, 0, 30), (3, 31, 30), (1, 62, 30)]);
        // 縱書 lays the row out from the right, `C-w L` included.
        let mut w = Windows::one();
        let two = w.split_on(1, Split::Beside, false, true).unwrap();
        w.split_on(two, Split::Beside, false, true);
        assert!(w.to_edge(1, Direction::Left, true));
        let (placed, rules) = w.place(Area::new(0, 0, 92, 10));
        let widths: Vec<_> = placed
            .iter()
            .map(|p| (p.id, p.area.x, p.area.width))
            .collect();
        assert_eq!(widths, [(2, 62, 30), (3, 31, 30), (1, 0, 30)]);
        assert_eq!((rules[0].area.x, rules[1].area.x), (61, 30));
    }

    #[test]
    fn the_heir_is_the_window_that_takes_the_room() {
        // Three stacked, as measured in nvim with `splitbelow`: the
        // middle's room and the keys go up, the top's to the middle, the
        // bottom's up.
        let mut w = Windows::one();
        let two = w.split(1, Split::Below).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        assert_eq!(w.heir(two), Some(1));
        assert_eq!(w.heir(1), Some(two));
        assert_eq!(w.heir(three), Some(two));
        // 1 | (2 / 3): closing 1 goes to the top of the column beside it,
        // and closing 3 to the window over it.
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        assert_eq!(w.heir(1), Some(two));
        assert_eq!(w.heir(two), Some(three));
        assert_eq!(w.heir(three), Some(two));
        // (1 / 2) | 3: closing 3 goes to the foot of the column before it.
        let mut w = Windows::one();
        let three = w.split(1, Split::Beside).unwrap();
        let two = w.split(1, Split::Below).unwrap();
        assert_eq!(w.heir(three), Some(two));
        assert_eq!(Windows::one().heir(1), None);
    }

    #[test]
    fn a_neighbour_is_found_by_geometry() {
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        let area = Area::new(0, 0, 81, 24);
        // From 1's middle row the step lands in the lower of the two on the
        // right; the cursor's own row will refine this (stage 2).
        assert_eq!(w.neighbour(1, Direction::Right, area), Some(three));
        assert_eq!(w.neighbour(1, Direction::Left, area), None);
        assert_eq!(w.neighbour(two, Direction::Down, area), Some(three));
        assert_eq!(w.neighbour(three, Direction::Up, area), Some(two));
        assert_eq!(w.neighbour(three, Direction::Left, area), Some(1));
        let mut w = Windows::one();
        let two = w.split_on(1, Split::Beside, false, true).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        assert_eq!(
            w.neighbour(1, Direction::Left, area),
            Some(three),
            "縱書 puts the second half on the left"
        );
        assert_eq!(w.neighbour(1, Direction::Right, area), None);
    }

    fn widths(w: &Windows, area: Area) -> Vec<u16> {
        w.place(area).0.iter().map(|p| p.area.width).collect()
    }

    fn heights(w: &Windows, area: Area) -> Vec<u16> {
        w.place(area).0.iter().map(|p| p.area.height).collect()
    }

    /// Three beside, sized 20, 59 and 39 of 120 columns.
    fn three_sized() -> Windows {
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        w.split(two, Split::Beside);
        let area = Area::new(0, 0, 120, 30);
        assert_eq!(widths(&w, area), [39, 39, 40]);
        assert!(w.resize(1, Split::Beside, Size::To(20), area));
        assert_eq!(widths(&w, area), [20, 58, 40], "the next one pays");
        assert!(w.resize(3, Split::Beside, Size::To(39), area));
        assert_eq!(
            widths(&w, area),
            [20, 59, 39],
            "and the one before, for the last"
        );
        w
    }

    /// A resize is exact to the cell, the row's other windows stay, and
    /// the widths come back when the screen does.
    #[test]
    fn a_resize_is_exact_to_the_cell_and_comes_back_with_the_screen() {
        let mut w = three_sized();
        let area = Area::new(0, 0, 120, 30);
        assert_eq!(widths(&w, Area::new(0, 0, 80, 30)), [13, 39, 26]);
        assert_eq!(widths(&w, area), [20, 59, 39], "120, 80, 120");
        assert!(w.resize(2, Split::Beside, Size::By(-9), area));
        assert_eq!(widths(&w, area), [20, 50, 48], "the next one is paid");
        assert!(w.resize(2, Split::Beside, Size::By(9), area));
        assert_eq!(widths(&w, area), [20, 59, 39]);
        // A height where no stack is: nothing to size.
        assert!(!w.resize(2, Split::Below, Size::By(1), area));
        assert!(!Windows::one().resize(1, Split::Beside, Size::By(1), area));
        // Shared equally again.
        w.equalise();
        assert_eq!(widths(&w, area), [39, 39, 40]);
        assert_eq!(w.shares(), [None, None]);
    }

    /// A resize stops at a floor and pushes no window further along; the
    /// most a window may have leaves every other one at its floor.
    #[test]
    fn a_resize_stops_at_the_floors() {
        let area = Area::new(0, 0, 120, 30);
        let mut w = three_sized();
        w.resize(2, Split::Beside, Size::By(100), area);
        assert_eq!(widths(&w, area), [20, 90, 8], "the first is not pushed");
        w.resize(2, Split::Beside, Size::To(1), area);
        assert_eq!(widths(&w, area), [20, 8, 90]);
        let mut w = three_sized();
        w.resize(2, Split::Beside, Size::Most, area);
        assert_eq!(widths(&w, area), [8, 102, 8]);
        // A column of two side by side needs both floors and their rule.
        let mut w = Windows::one();
        let two = w.split(1, Split::Below).unwrap();
        let three = w.split(two, Split::Beside).unwrap();
        let four = w.split(1, Split::Beside).unwrap();
        // (1 | 4) over (2 | 3), then 4 split below: 1 | (4 / 5).
        let five = w.split(four, Split::Below).unwrap();
        assert_eq!(w.leaves(), [1, four, five, two, three]);
        w.resize(two, Split::Below, Size::Most, area);
        assert_eq!(
            heights(&w, area),
            [6, 3, 3, 24, 24],
            "the row above keeps two windows' rows"
        );
        w.resize(1, Split::Beside, Size::Most, area);
        assert_eq!(widths(&w, area)[..3], [111, 8, 8]);
    }

    /// A width set on a window of a column moves the column's edge, as
    /// vim's `:vertical resize` does (measured in nvim on A | B/C | D).
    #[test]
    fn a_width_in_a_column_is_the_columns() {
        let area = Area::new(0, 0, 121, 30);
        let mut w = Windows::one();
        let b = w.split(1, Split::Beside).unwrap();
        let d = w.split(b, Split::Beside).unwrap();
        let c = w.split(b, Split::Below).unwrap();
        assert_eq!(w.leaves(), [1, b, c, d]);
        assert_eq!(widths(&w, area), [39, 39, 39, 41]);
        assert!(w.resize(c, Split::Beside, Size::By(10), area));
        assert_eq!(widths(&w, area), [39, 49, 49, 31]);
        assert!(w.resize(d, Split::Beside, Size::By(6), area));
        assert_eq!(widths(&w, area), [39, 43, 43, 37], "the column pays");
        // …and a height on it is its own, the window below paying.
        assert!(w.resize(b, Split::Below, Size::To(20), area));
        assert_eq!(heights(&w, area), [30, 20, 10, 30]);
    }

    /// The edge a drag moves is the row's that made it: only the two
    /// places either side change, a rule beside a column moves the column,
    /// and a stack's edge is the upper window's last row.
    #[test]
    fn a_drag_moves_one_edge_to_the_cell() {
        let area = Area::new(0, 0, 121, 30);
        let mut w = Windows::one();
        let b = w.split(1, Split::Beside).unwrap();
        let d = w.split(b, Split::Beside).unwrap();
        let c = w.split(b, Split::Below).unwrap();
        let (_, rules) = w.place(area);
        // 1 | b/c | d: the rule after the column is at 79, c its near side.
        let right = rules.iter().find(|r| r.second == d).copied().unwrap();
        assert_eq!((right.area.x, right.first), (79, c));
        let edge = |r: Rule| (r.how, r.first, r.second);
        assert!(w.drag(edge(right), 90, area));
        assert_eq!(widths(&w, area), [39, 50, 50, 30]);
        assert_eq!(
            w.place(area).1[1].area.x,
            90,
            "the rule is under the pointer"
        );
        assert!(!w.drag(edge(right), 90, area), "it is there already");
        assert!(w.drag(edge(right), 200, area));
        assert_eq!(widths(&w, area), [39, 72, 72, 8], "stopped at the floor");
        assert!(w.drag(edge(right), 0, area));
        assert_eq!(
            widths(&w, area),
            [39, 8, 8, 72],
            "the first window is not the edge's"
        );
        // The stack in the column: b's last row is the edge, at row 14.
        let edges = w.stack_edges(area);
        assert_eq!(edges.len(), 1);
        let stack = edges[0];
        assert_eq!((stack.first, stack.second), (b, c));
        assert_eq!(stack.area, Area::new(40, 14, 8, 1));
        assert!(w.drag(edge(stack), 20, area));
        assert_eq!(heights(&w, area), [30, 21, 9, 30]);
        assert_eq!(w.stack_edges(area)[0].area.y, 20);
        assert!(w.drag(edge(stack), 29, area));
        assert_eq!(heights(&w, area), [30, 27, 3, 30]);
        // A double click's answer: that row equal again, the other as it is.
        assert!(w.equalise_row(edge(stack)));
        assert_eq!(heights(&w, area), [30, 15, 15, 30]);
        assert_eq!(widths(&w, area), [39, 8, 8, 72]);
        assert!(!w.equalise_row((Split::Below, 1, d)), "no such edge");
    }

    /// A row laid out from the right is sized by the same rules, mirrored:
    /// the next window, which pays, is the one on the left.
    #[test]
    fn a_row_from_the_right_is_sized_mirrored() {
        let area = Area::new(0, 0, 92, 10);
        let mut w = Windows::one();
        let two = w.split_on(1, Split::Beside, false, true).unwrap();
        let three = w.split_on(two, Split::Beside, false, true).unwrap();
        let xs = |w: &Windows| -> Vec<(u16, u16)> {
            w.place(area)
                .0
                .iter()
                .map(|p| (p.area.x, p.area.width))
                .collect()
        };
        assert_eq!(xs(&w), [(62, 30), (31, 30), (0, 30)]);
        assert!(w.resize(1, Split::Beside, Size::By(5), area));
        assert_eq!(xs(&w), [(57, 35), (31, 25), (0, 30)]);
        // The rule between 2 and 3 stands at 30; dragged to the left edge
        // it stops at 3's floor, and 2 has the room.
        let rule = w.place(area).1[1];
        assert_eq!((rule.area.x, rule.first, rule.second), (30, two, three));
        assert!(w.drag((rule.how, rule.first, rule.second), 20, area));
        assert_eq!(xs(&w), [(57, 35), (21, 35), (0, 20)]);
        assert!(w.drag((rule.how, rule.first, rule.second), 0, area));
        assert_eq!(xs(&w), [(57, 35), (9, 47), (0, 8)]);
    }

    /// **A row sized by hand keeps its sizes**: a split halves the window
    /// split, a close gives the room to the heir — both to the cell, as
    /// vim's do without `equalalways` (measured in nvim with `splitright`
    /// and `splitbelow`: 20 30 69, the last split and its new window
    /// closed, 20 30 69 again; the first closed, 51 69; the middle, 51 69;
    /// the last, 20 100) — and a row nobody sized stays equal.
    #[test]
    fn a_split_and_a_close_keep_the_sizes_of_a_row_sized_by_hand() {
        let area = Area::new(0, 0, 120, 30);
        // A window split and the new one closed is the size it was,
        // wherever it stands in its row.
        for at in [1, 2, 3] {
            let mut w = three_sized();
            let four = w.split(at, Split::Beside).unwrap();
            assert_eq!(w.heir(four), Some(at));
            assert!(w.close(four));
            assert_eq!(widths(&w, area), [20, 59, 39], "split at {at}");
        }
        let mut w = three_sized();
        let four = w.split(2, Split::Beside).unwrap();
        assert_eq!(w.leaves(), [1, 2, four, 3]);
        assert_eq!(widths(&w, area), [20, 29, 29, 39]);
        // The middle's room goes to the one before it, with their rule.
        assert!(w.close(2));
        assert_eq!(widths(&w, area), [50, 29, 39]);
        assert_eq!(w.leaves(), [1, four, 3]);
        // The last one's too…
        assert!(w.close(3));
        assert_eq!(widths(&w, area), [50, 69]);
        // …and the first one's to the one after it.
        let mut w = three_sized();
        assert!(w.close(1));
        assert_eq!(widths(&w, area), [80, 39]);
        // Split across the row, the window keeps its place in it.
        let mut w = three_sized();
        w.split(2, Split::Below);
        assert_eq!(widths(&w, area), [20, 59, 59, 39]);
        assert_eq!(heights(&w, area), [30, 15, 15, 30]);
        // A stack has no rule to take out of the halves.
        let tall = Area::new(0, 0, 80, 40);
        let mut w = Windows::one();
        let two = w.split(1, Split::Below).unwrap();
        w.resize(1, Split::Below, Size::To(11), tall);
        assert_eq!(heights(&w, tall), [11, 29]);
        let three = w.split(two, Split::Below).unwrap();
        assert_eq!(heights(&w, tall), [11, 15, 14]);
        assert!(w.close(three));
        assert_eq!(heights(&w, tall), [11, 29]);
        let three = w.split(1, Split::Below).unwrap();
        assert_eq!(heights(&w, tall), [6, 5, 29]);
        assert!(w.close(three));
        assert_eq!(heights(&w, tall), [11, 29]);
        // Nobody sized this one: four, then three, equal.
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        let three = w.split(two, Split::Beside).unwrap();
        let four = w.split(1, Split::Beside).unwrap();
        assert_eq!(widths(&w, Area::new(0, 0, 123, 9)), [30, 30, 30, 30]);
        assert!(w.close(two));
        assert_eq!(w.leaves(), [1, four, three]);
        assert_eq!(widths(&w, Area::new(0, 0, 122, 9)), [40, 40, 40]);
    }

    /// **A run taken apart weighs the sum under it**, and one put together
    /// shares the weight it had: turning a split and turning it back
    /// leaves every width where it was.
    #[test]
    fn a_turned_split_keeps_its_two_weights() {
        let area = Area::new(0, 0, 120, 30);
        let mut w = three_sized();
        // 1 | 2 | 3 as 1 | (2 | 3): turning 1's split puts 1 over 2 | 3,
        // which weighs 59 + 39 against 1's 20.
        assert!(w.transpose(1));
        assert_eq!(heights(&w, area), [5, 25, 25]);
        assert_eq!(widths(&w, area), [120, 71, 48]);
        assert!(w.transpose(1));
        assert_eq!(widths(&w, area), [20, 59, 39], "and back");
        // Turning the inner split stacks 2 on 3 in the room they had.
        assert!(w.transpose(3));
        assert_eq!(widths(&w, area), [20, 99, 99]);
        assert_eq!(heights(&w, area), [30, 18, 12]);
        assert!(w.transpose(3));
        assert_eq!(widths(&w, area), [20, 59, 39]);
        // Rows nobody sized are one equal row once joined.
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        assert!(w.transpose(three));
        assert_eq!(widths(&w, Area::new(0, 0, 92, 10)), [30, 30, 30]);
        // A column closed down to the row inside it: 1 | (2 / (3 | 4)).
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        w.split(three, Split::Beside);
        w.resize(1, Split::Beside, Size::To(20), area);
        assert_eq!(widths(&w, area), [20, 99, 49, 49]);
        assert!(w.close(two));
        assert_eq!(
            widths(&w, area),
            [20, 49, 49],
            "the row inside shares the column's room"
        );
        // Windows trade places and the places keep their sizes.
        let mut w = three_sized();
        assert!(w.swap(1, 3));
        assert_eq!(w.leaves(), [3, 2, 1]);
        assert_eq!(widths(&w, area), [20, 59, 39]);
        assert!(w.rotate(1, true));
        assert_eq!(widths(&w, area), [20, 59, 39]);
        // To an edge: a new equal split at the root, the rest as they were.
        assert!(w.to_edge(2, Direction::Up, false));
        assert_eq!(heights(&w, area), [15, 15, 15]);
        assert!(w.only(2));
        assert_eq!(w.place(area).0[0].area, area);
    }

    /// **No window is laid out under its floor while its row has the room
    /// for every floor**: the short ones have their floors out of what the
    /// others have over theirs, the weights stay, and the sizes set by
    /// hand are back when the room is. A room with not every floor in it
    /// is shared equally.
    #[test]
    fn a_small_room_lays_no_window_under_its_floor() {
        let area = Area::new(0, 0, 120, 30);
        let w = three_sized();
        let kept = w.shares();
        // 38 cells to share: by the weights 6, 19 and 13.
        let small = widths(&w, Area::new(0, 0, 40, 30));
        assert_eq!(small, [8, 18, 12]);
        assert_eq!(w.shares(), kept, "laying out writes nothing");
        assert_eq!(widths(&w, area), [20, 59, 39]);
        // The floors and nothing over: 8 | 8 | 8 with two rules.
        assert_eq!(widths(&w, Area::new(0, 0, 26, 30)), [8, 8, 8]);
        // Not every floor: an equal row, as one nobody sized is there.
        let mut equal = Windows::one();
        let two = equal.split(1, Split::Beside).unwrap();
        equal.split(two, Split::Beside);
        for width in [25, 20, 9, 2, 0] {
            let tight = Area::new(0, 0, width, 30);
            assert_eq!(widths(&w, tight), widths(&equal, tight), "{width}");
        }
        // One window at the most, then the room taken by two sidebars.
        let mut w = three_sized();
        w.resize(2, Split::Beside, Size::Most, area);
        assert_eq!(widths(&w, area), [8, 102, 8]);
        assert_eq!(widths(&w, Area::new(0, 0, 48, 30)), [8, 30, 8]);
        // A stack: 5 rows over 25, in 10 rows and in 5.
        let mut w = Windows::one();
        w.split(1, Split::Below);
        w.resize(1, Split::Below, Size::To(5), area);
        assert_eq!(heights(&w, area), [5, 25]);
        assert_eq!(heights(&w, Area::new(0, 0, 120, 10)), [3, 7]);
        assert_eq!(heights(&w, Area::new(0, 0, 120, 5)), [2, 3]);
        // A half that is a row of its own needs all of its floors:
        // 1 | (2 / (3 | 4 | 5)) in 40 columns, 26 of them the column's.
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        let three = w.split(two, Split::Below).unwrap();
        let four = w.split(three, Split::Beside).unwrap();
        w.split(four, Split::Beside);
        assert_eq!(
            widths(&w, Area::new(0, 0, 40, 30)),
            [13, 26, 8, 8, 8],
            "the equal halves would leave 3, 4 and 5 six columns each"
        );
        // A resize in a room held at the floors that changes nothing
        // leaves the weights the row had.
        let mut w = three_sized();
        let small = Area::new(0, 0, 40, 30);
        assert!(w.resize(1, Split::Beside, Size::To(8), small));
        assert!(w.resize(1, Split::Beside, Size::To(1), small));
        assert_eq!(w.shares(), kept);
        assert_eq!(widths(&w, area), [20, 59, 39]);
    }

    /// **A size a window already has writes nothing**, so a row nobody
    /// sized is still shared equally when the next window opens in it.
    #[test]
    fn a_resize_that_changes_nothing_leaves_a_row_equal() {
        let area = Area::new(0, 0, 100, 10);
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        assert_eq!(widths(&w, area), [49, 50]);
        assert!(w.resize(two, Split::Beside, Size::To(50), area));
        assert!(w.resize(two, Split::Beside, Size::By(0), area));
        assert!(w.resize(1, Split::Beside, Size::To(49), area));
        let rule = w.place(area).1[0];
        assert!(!w.drag((rule.how, rule.first, rule.second), rule.area.x, area));
        assert_eq!(w.shares(), [None], "nobody sized it");
        w.split(two, Split::Beside);
        assert_eq!(widths(&w, area), [32, 32, 34]);
        // One that changes a cell makes it a row sized by hand.
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        assert!(w.resize(1, Split::Beside, Size::To(50), area));
        w.split(two, Split::Beside);
        assert_eq!(widths(&w, area), [50, 24, 24]);
    }

    /// A split taken back leaves every weight and the zoom as they were,
    /// and the id the new window had is not given out again.
    #[test]
    fn a_split_is_taken_back() {
        let area = Area::new(0, 0, 122, 30);
        let mut w = Windows::one();
        let two = w.split(1, Split::Beside).unwrap();
        w.resize(1, Split::Beside, Size::To(81), area);
        assert_eq!(widths(&w, area), [81, 40]);
        w.zoom(two);
        let kept = w.clone();
        // 81 less the rule halves to 40 and 40: three alike, an equal row.
        let three = w.split(1, Split::Beside).unwrap();
        assert_eq!(widths(&w, area), [40, 40, 40]);
        let mut other = w.clone();
        assert!(!other.put_back(kept.clone()), "the windows are not its");
        assert_eq!(other, w);
        assert!(w.close(three));
        assert!(w.put_back(kept));
        assert_eq!(w.zoomed(), Some(two));
        w.unzoom();
        assert_eq!(widths(&w, area), [81, 40]);
        assert!(w.split(1, Split::Below).unwrap() > three);
    }

    /// A zoomed window has the whole area, the others an empty one each in
    /// their places in the order, and the tree is as it was underneath.
    #[test]
    fn a_zoomed_window_has_the_whole_area() {
        let area = Area::new(3, 2, 120, 30);
        let mut w = three_sized();
        assert!(!Windows::one().zoom(1), "one window has it all already");
        assert!(!w.zoom(9));
        assert!(w.zoom(2));
        let (placed, rules) = w.place(area);
        assert!(rules.is_empty());
        assert!(w.stack_edges(area).is_empty());
        assert_eq!(placed.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(placed[1].area, area);
        assert_eq!(placed[0].area, Area::new(3, 2, 0, 0));
        assert_eq!(placed[2].area, Area::new(3, 2, 0, 0));
        assert_eq!(
            w.neighbour(2, Direction::Right, area),
            Some(3),
            "its neighbours are the tree's"
        );
        assert!(w.unzoom());
        assert!(!w.unzoom());
        assert_eq!(widths(&w, area), [20, 59, 39]);
        // Whatever moves a window or sizes one lays them all out again.
        let acts: [&dyn Fn(&mut Windows); 9] = [
            &|w| {
                w.split(2, Split::Below);
            },
            &|w| {
                w.close(1);
            },
            &|w| {
                w.only(2);
            },
            &|w| {
                w.transpose(2);
            },
            &|w| {
                w.swap(1, 2);
            },
            &|w| {
                w.rotate(2, true);
            },
            &|w| {
                w.to_edge(2, Direction::Down, false);
            },
            &|w| {
                w.resize(2, Split::Beside, Size::By(1), area);
            },
            &|w| w.equalise(),
        ];
        for act in acts {
            let mut w = three_sized();
            w.zoom(2);
            act(&mut w);
            assert_eq!(w.zoomed(), None);
        }
        // What finds nothing to do leaves the zoom on.
        let idle: [&dyn Fn(&mut Windows) -> bool; 6] = [
            &|w| w.resize(2, Split::Below, Size::By(1), area),
            &|w| w.drag((Split::Below, 1, 2), 9, area),
            &|w| w.equalise_row((Split::Below, 1, 2)),
            &|w| w.transpose(9),
            &|w| w.swap(2, 2),
            &|w| w.close(9),
        ];
        for act in idle {
            let mut w = three_sized();
            w.zoom(2);
            assert!(!act(&mut w));
            assert_eq!(w.zoomed(), Some(2));
        }
    }

    /// What a session keeps: nothing for a row shared equally, the two
    /// weights of each split of a row sized by hand.
    #[test]
    fn the_weights_are_given_and_taken_back() {
        let area = Area::new(0, 0, 120, 30);
        let mut w = three_sized();
        w.split(1, Split::Below);
        // beside(below(1, 4), beside(2, 3)): the stack is equal.
        let kept = w.shares();
        assert_eq!(kept, [Some((20, 98)), None, Some((59, 39))]);
        let mut again = Windows::one();
        let two = again.split(1, Split::Beside).unwrap();
        again.split(two, Split::Beside);
        again.split(1, Split::Below);
        assert_eq!(widths(&again, area), [39, 39, 39, 40]);
        assert!(again.set_shares(&kept));
        assert_eq!(widths(&again, area), [20, 20, 59, 39]);
        assert_eq!(again, w);
        assert!(!again.set_shares(&[None]), "not this tree's");
        assert!(again.set_shares(&[None, None, None]));
        assert_eq!(widths(&again, area), [39, 39, 39, 40]);
    }
}
