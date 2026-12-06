//! The command row's standing content (#122, #302).
//!
//! What the keys mean from where the cursor is standing, one line of it.

use super::*;
use crate::input::Key;
use yumete_cjk::actions::Place;
use yumete_cjk::actions::{NormalCmd, PlaceCmd};

/// **The six keys a sidebar walks by**, as its hint row writes them: a row,
/// a page, the two ends.
const WALKING: &[(Key, PlaceCmd)] = &[
    (Key::Char('j'), PlaceCmd::MoveLineDown),
    (Key::Char('k'), PlaceCmd::MoveLineUp),
    (Key::Char('J'), PlaceCmd::PageDown),
    (Key::Char('K'), PlaceCmd::PageUp),
    (Key::Char('g'), PlaceCmd::GotoFileStart),
    (Key::Char('G'), PlaceCmd::GotoLastLine),
];

/// **走到下一區那個鍵的名字**：`\u{2423}w`。
///
/// `\u{2423}`（OPEN BOX）就是空格鍵，一根橫綫兩端向上：省地方，讀者也看得懂。
///
/// Warning: **`C-w` 不寫了。** 同一件事兩種按法，而鍵位那一行是硬砍的——兩種都寫
/// 要十一格，寫一種只要三格，省下的八格後面還排着別的鍵。`C-w` 照樣管用。
///
/// Warning: **這一支不分語言**：`\u{2423}` 在哪種語言裏都是那個記號。
fn back_to_text_key() -> &'static str {
    "\u{2423}w"
}

/// **The keys that page a float, as the row names them**: `C-d/C-u PgDn/PgUp`,
/// helix's popup keys. `C-f`/`C-b` page it too (`on_key_now`) and are left out:
/// four names say it, six only make the row longer.
fn float_paging_keys() -> String {
    use super::places::hint_key;
    let pair = |a: Key, b: Key| format!("{}/{}", hint_key(a), hint_key(b));
    format!(
        "{} {}",
        pair(Key::Ctrl('d'), Key::Ctrl('u')),
        pair(Key::PageDown, Key::PageUp)
    )
}

impl Editor {
    /// **What `Enter` and `Esc` do while a list's filter is typed**
    /// (`[editor] picker_browse`): `Enter 保留筛选  Esc 取消`, the keys as
    /// they are bound now, for the right end of the filter line, which has
    /// the hint row's place while it is typed. `None` when no filter is
    /// being typed, or no key does either.
    pub fn filter_line_keys(&self) -> Option<String> {
        if !self.picker_box_is_a_search() {
            return None;
        }
        let cell = |spec: &[(Key, PlaceCmd)], says: String| {
            self.place_hint(Place::Picker, spec)
                .map(|keys| format!("{keys} {says}"))
        };
        let cells: Vec<String> = [
            cell(
                &[(Key::Enter, PlaceCmd::Confirm)],
                say!("hint.picker.keep-filter"),
            ),
            cell(
                &[(Key::Esc, PlaceCmd::NormalMode)],
                say!("hint.picker.cancel-search"),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!cells.is_empty()).then(|| cells.join("  "))
    }

    /// **The motions a vim operator may end with, as one line**.
    ///
    /// Warning: **Not a hand-written list inside the message**: a list of keys
    /// is data, and writing it out a second time in prose is how the two come
    /// apart.
    fn vim_motion_list() -> String {
        // The table's own order, which groups them the way a reader learnt
        // them (words, then the line, then down the page, then find).
        let mut out: Vec<&str> = yumete_cjk::keymap::VIM_MOTIONS
            .iter()
            .map(|(k, _)| *k)
            .collect();
        // Warning: **The table is not the whole truth**: what
        // `vim_operator_key` actually asks is [`crate::vim::step_for`], and
        // that match arm takes more than `VIM_MOTIONS` lists. `h`/`l`/`␣` are
        // one grapheme; `ge`/`gE` are vim's 「back to the end of the previous
        // word」, which the table leaves out because helix's `ge` means
        // something else; `;`/`,` are 「that find again」 and live in
        // `vim_operator_key` because the editor remembers which find it was;
        // `s` is vim-surround's; `/` `?` `n` `N` `gn` `gN` ask the last
        // search, which the editor keeps too.
        out.extend([
            "h", "l", "␣", "ge", "gE", ";", ",", "/", "?", "n", "N", "gn", "gN", "s",
        ]);
        out.join(" ")
    }

    /// What the row below the status line should say when nothing is being
    /// typed into it.
    ///
    /// The two rows answer two different questions and that is the whole
    /// design: the upper one is **where am I** — mode, file, position — and
    /// never changes shape, so the eye always finds the same thing in the same
    /// place; this one is **what just happened, and what can I press**, and is
    /// blank when there is neither.
    ///
    /// In priority order, because only one of them can be the answer: a message
    /// about the thing that just happened, then the keys that would finish a
    /// sequence already begun, then the keys of the pane or mode holding the
    /// keyboard. A key sequence a reader has begun and cannot finish is the
    /// worst of the three to be left alone with, but a message about what just
    /// happened is rarer and more urgent, so it wins.
    pub fn hint(&self) -> Hint {
        if !self.status.is_empty() {
            return Hint::Says(self.status.clone());
        }
        if let Some(keys) = self.pending_keys() {
            return keys;
        }
        // **信息那一格：讀，不是走進去**（#293、#426）。這一行只說它真有的那
        // 幾個鍵，而標題寫的是**此刻擺着哪一種**——五種共用一格，只寫「信息」
        // 的話讀者不知道眼前這一則是字典還是診斷。
        if let Some(side) = self.panel_focus() {
            // Warning: **問的是「這一格是信息嗎」，不是「它此刻有東西嗎」**。空着的時候問後者會落到下面那一行通用
            // 的邊欄提示上——而那一行寫着 `Tab 換視圖`、不寫 `PgUp PgDn`，於是
            // 一個空面板教的是一套它没有的鍵。標題同理：空着寫「信息」。
            if self.panel(side).map(|p| p.view()) == Some(crate::sidebar::View::Info) {
                let what = match self.info_in_this_sidebar(side) {
                    Some(one) => crate::messages::say(one.tag(), &[]),
                    None => say!("label.panel.info"),
                };
                // Warning: **一段文章是「滾」，一張單子是「上下」**。百科軟折行，`j` 走的是一屏
                // 行；字典、記錄、診斷是一條一條，`j` 走的是一條。同一個鍵兩
                // 件事，這一行得說對是哪一件。
                let walk = match self.info_in_this_sidebar(side) {
                    Some(crate::sidebar::Info::Wiki) => say!("hint.sidebar.scroll"),
                    _ => say!("hint.sidebar.move"),
                };
                let sidebar = |spec: &[(Key, PlaceCmd)], says: String| {
                    self.place_hint(Place::Sidebar, spec)
                        .map(|keys| (keys.into(), says))
                };
                return Hint::Keys(
                    what,
                    [
                        // Warning: **`J K g G` 也寫上**。
                        // 它們在這一格上真的管用，而通用那一行一格就寫得下
                        // `j k J K g G`——只寫 `j k` 是漏報。
                        sidebar(WALKING, walk),
                        // Warning: **`w` 也要寫上**，而它也要真的管用（見
                        // `info_command`）——兩件事是一起的。
                        sidebar(
                            &[(Key::Char('w'), PlaceCmd::CycleSidebarWidth)],
                            say!("hint.sidebar.width"),
                        ),
                        sidebar(
                            &[(Key::Char('q'), PlaceCmd::LeaveSidebar)],
                            say!("hint.to-the-text"),
                        ),
                        Some((back_to_text_key().into(), say!("hint.sidebar.back-to-text"))),
                    ]
                    .into_iter()
                    .flatten()
                    // **改動那一格多兩個自己的鍵**。擺在最前面：這一
                    // 格是為它們開的，而通用那幾個每一扇都有。
                    .chain(match self.info_in_this_sidebar(side) {
                        Some(crate::sidebar::Info::Change) => [
                            sidebar(
                                &[(Key::Char('u'), PlaceCmd::RestoreChange)],
                                say!("hint.change.restore"),
                            ),
                            sidebar(
                                &[(Key::Char('y'), PlaceCmd::YankOldText)],
                                say!("hint.change.yank"),
                            ),
                        ]
                        .into_iter()
                        .flatten()
                        .collect(),
                        Some(crate::sidebar::Info::Dictionary)
                            if self.character_info_text().is_some() =>
                        {
                            sidebar(
                                &[(Key::Char('y'), PlaceCmd::YankOldText)],
                                say!("hint.character-info.yank"),
                            )
                            .into_iter()
                            .collect()
                        }
                        _ => Vec::new(),
                    })
                    .collect::<Vec<_>>(),
                );
            }
        }
        // **In the box, before anything about the panel around it** (#419):
        // the keys are in a field, and the one that is not obvious is what
        // `Enter` does with them.
        //
        // Warning: **`Enter` 兩種範圍下說同一句**：兩種都是「去看結果」，一個鍵一個
        // 意思。
        //
        // Warning: **This row does not say 「Tab 下一格」**: `Tab` does not do
        // that in either state. In the box it falls through to nothing; in the
        // panel it walks the slot's views. The next cell is `↓`.
        // **挑選器的鍵寫在這一行，不寫在面板裏**，同搜索面板——騰出來的那一行
        // 歸名單。
        //
        // **一扇挑選器只有一行提示**：它没有層。次序裏移動那一格把 `Tab`/`S-Tab`
        // 寫在前面，那兩個更順手。
        if let Some(picker) = self.picker() {
            let title = picker.title.clone();
            // **With the keys on its list a picker's row names the list's
            // keys**, each where it does something on this entry. While a
            // filter is typed the terminal front end draws the filter line in
            // this row's place; the row for that state names `Enter` and
            // `Esc` by what they do there, which is not opening and closing.
            let listing = self.picker_lists();
            let searching = self.picker_box_is_a_search();
            let place = match listing {
                true => Place::PickerList,
                false => Place::Picker,
            };
            let picker_keys = |spec: &[(Key, PlaceCmd)], says: String| {
                self.place_hint(place, spec).map(|keys| (keys.into(), says))
            };
            // **`:history`'s rows take `Enter` by what they are and how the
            // list is read**: an unsaved state is walked to, so undo and redo
            // still reach the rest; a saved version or a commit opens alone,
            // beside the buffer, or beside the version before it. The row
            // says which, by the same answer `Enter` acts on; a version with
            // no text to open has no `Enter` to name.
            use crate::picker::Item;
            use crate::versions::HistoryMode;
            let version = matches!(
                picker.chosen(),
                Some(Item::Version(..) | Item::UndoState(..) | Item::Commit(..))
            );
            let enter = match (
                picker.chosen(),
                self.history_enter_compares(),
                self.history_mode(),
            ) {
                (Some(Item::UndoState(..)), ..) => self
                    .history_list_is_live()
                    .then(|| say!("hint.picker.go-to-state")),
                (Some(Item::Version(..) | Item::Commit(..)), None, _) => None,
                (Some(Item::Version(..) | Item::Commit(..)), Some(false), _) => {
                    Some(say!("hint.picker.open-beside"))
                }
                (Some(Item::Version(..) | Item::Commit(..)), Some(true), HistoryMode::Changes) => {
                    Some(say!("hint.picker.compare-before"))
                }
                (Some(Item::Version(..) | Item::Commit(..)), Some(true), _) => {
                    Some(say!("hint.picker.compare-now"))
                }
                // The revision picker lists the files changed since a row,
                // and takes a query no row answers as a revision.
                (Some(Item::Revision(..)), ..) => Some(say!("hint.picker.list-changed")),
                (None, ..) if picker.revisions && !picker.query().trim().is_empty() => {
                    Some(say!("hint.picker.as-revision"))
                }
                _ => Some(say!("hint.picker.open")),
            };
            let enter = match searching {
                true => Some(say!("hint.picker.keep-filter")),
                false => enter,
            };
            let walk: &[(Key, PlaceCmd)] = match listing {
                true => &[
                    (Key::Char('j'), PlaceCmd::MoveLineDown),
                    (Key::Char('k'), PlaceCmd::MoveLineUp),
                ],
                false => &[
                    (Key::Tab, PlaceCmd::NextEntry),
                    (Key::BackTab, PlaceCmd::PrevEntry),
                    (Key::Up, PlaceCmd::PrevEntry),
                    (Key::Down, PlaceCmd::NextEntry),
                ],
            };
            // **三種讀法只在歷史版本那一扇寫**：這一格只說 `A-p` 換讀法，眼下是哪一種
            // 寫在挑選器的標題上——標題是每一種寬度都畫得出的那一行。
            let reading = self
                .history_list_is_live()
                .then(|| say!("hint.picker.next-reading"));
            // **The way out is never the cell a narrow row cuts.** With the
            // keys on the list, the keys that close it come right after
            // `Enter`; while a filter is typed, `Esc` that gives the list back does. A
            // picker that is typed into keeps `Esc` last, as it always had.
            let (leave, says): (&[(Key, PlaceCmd)], String) = match (listing, searching) {
                (true, _) => (
                    &[
                        (Key::Esc, PlaceCmd::NormalMode),
                        (Key::Char('q'), PlaceCmd::NormalMode),
                    ],
                    say!("hint.close"),
                ),
                (false, true) => (
                    &[(Key::Esc, PlaceCmd::NormalMode)],
                    say!("hint.picker.cancel-search"),
                ),
                (false, false) => (&[(Key::Esc, PlaceCmd::NormalMode)], say!("hint.close")),
            };
            let leave_early = listing || searching;
            let mut keys: KeyRows = [
                enter.and_then(|says| picker_keys(&[(Key::Enter, PlaceCmd::Confirm)], says)),
                leave_early
                    .then(|| picker_keys(leave, says.clone()))
                    .flatten(),
                reading.and_then(|says| {
                    picker_keys(&[(Key::Alt('p'), PlaceCmd::CycleHistoryMode)], says)
                }),
                listing
                    .then(|| {
                        picker_keys(
                            &[(Key::Char('/'), PlaceCmd::FilterEntries)],
                            say!("hint.picker.search"),
                        )
                    })
                    .flatten(),
                picker_keys(walk, say!("hint.sidebar.move")),
            ]
            .into_iter()
            .flatten()
            .collect();
            // **`h` is named where there is a folder above, `l` where the
            // highlight is on a folder to enter**, and `v` and `V` where it
            // is on one file: elsewhere they do nothing.
            if listing {
                let mut folders: Vec<(Key, PlaceCmd)> = Vec::new();
                if self.picker_can_go_up() {
                    folders.push((Key::Char('h'), PlaceCmd::ParentFolder));
                }
                if self.picker_stands_on_a_folder() {
                    folders.push((Key::Char('l'), PlaceCmd::EnterFolder));
                }
                let says = match folders.len() {
                    2 => say!("hint.picker.folders"),
                    _ if self.picker_can_go_up() => say!("hint.picker.folder-up"),
                    _ => say!("hint.picker.folder-in"),
                };
                if !folders.is_empty() {
                    keys.extend(picker_keys(&folders, says));
                }
            }
            if listing && self.picker_stands_on_a_file() {
                keys.extend(picker_keys(
                    &[
                        (Key::Char('v'), PlaceCmd::EntryHistoryChanges),
                        (Key::Char('V'), PlaceCmd::EntryHistoryDiff),
                    ],
                    say!("hint.picker.entry-history"),
                ));
            }
            // **`x` and `c` where a filter is in force**, after the keys that
            // walk the list, so a narrow row cuts them before those: with the
            // list whole `c` is `/` and `x` has nothing to clear.
            if self.picker_filter().is_some() {
                keys.extend(picker_keys(
                    &[(Key::Char('x'), PlaceCmd::ClearFilter)],
                    say!("hint.picker.clear-filter"),
                ));
                keys.extend(picker_keys(
                    &[(Key::Char('c'), PlaceCmd::NewFilter)],
                    say!("hint.picker.new-filter"),
                ));
            }
            // **`d` and `r` where the highlight is on a file or folder on
            // disk, `a` where there is a folder to make one in**: in a
            // picker of buffers, versions or places they do nothing.
            if listing && self.picked_on_disk().is_some() {
                keys.extend(picker_keys(
                    &[
                        (Key::Char('d'), PlaceCmd::TrashEntry),
                        (Key::Char('r'), PlaceCmd::RenameEntry),
                    ],
                    say!("hint.picker.trash-rename"),
                ));
            }
            if listing && self.picker_folder_for_new().is_some() {
                keys.extend(picker_keys(
                    &[(Key::Char('a'), PlaceCmd::NewEntry)],
                    say!("hint.picker.new-entry"),
                ));
            }
            // **跳過哪些，只在走磁碟那幾扇寫**。緩衝區、百科、粘貼那幾扇没有篩子，
            // `A-h` 在那裏什麼都不做——没綁的鍵不許寫進提示行。
            if let Some(sieve) = picker.sieve.as_ref() {
                let skipping = match (sieve.hidden, sieve.ignored) {
                    (false, false) => say!("hint.picker.skip-hidden-and-ignored"),
                    (false, true) => say!("hint.picker.skip-hidden"),
                    (true, false) => say!("hint.picker.skip-ignored"),
                    (true, true) => say!("hint.picker.search-everything"),
                };
                keys.extend(picker_keys(
                    &[(Key::Alt('h'), PlaceCmd::CycleHiddenFiles)],
                    skipping,
                ));
            }
            // **`A-t` where the row is a split point**, whose branch has a
            // tip to count from; **`C-o` in a changed-files list for a
            // revision**, which has the revisions to go back to.
            let split = matches!(
                picker.chosen(),
                Some(Item::Revision(_, ref row)) if row.labels.iter().any(|(_, split)| *split)
            );
            if split {
                keys.extend(picker_keys(
                    &[(Key::Alt('t'), PlaceCmd::OpenEntryFromTip)],
                    say!("hint.picker.from-tip"),
                ));
            }
            if picker.since.is_some() {
                keys.extend(picker_keys(
                    &[(Key::Ctrl('o'), PlaceCmd::BackToRevisions)],
                    say!("hint.picker.other-revision"),
                ));
            }
            // **放回一整版，只在歷史版本那一扇寫，而且那一行得有正文可放**——別的挑選器裏、
            // 没有正文的那一行上，那個鍵什麼都不做。
            if version && self.history_row_has_text() {
                keys.extend(picker_keys(
                    &[(Key::Alt('r'), PlaceCmd::RestoreVersion)],
                    say!("hint.picker.restore-version"),
                ));
            }
            // **The paging keys are named where the preview has a page to
            // turn**: more rows than its pane, or a page already turned.
            if self.picker_preview_pages() {
                let paging: &[(Key, PlaceCmd)] = match listing {
                    true => &[
                        (Key::Char('J'), PlaceCmd::PagePreviewDown),
                        (Key::Char('K'), PlaceCmd::PagePreviewUp),
                    ],
                    false => &[
                        (Key::Ctrl('f'), PlaceCmd::PagePreviewDown),
                        (Key::Ctrl('b'), PlaceCmd::PagePreviewUp),
                    ],
                };
                keys.extend(picker_keys(paging, say!("hint.picker.page-preview")));
            }
            if !leave_early {
                keys.extend(picker_keys(leave, says));
            }
            return Hint::Keys(title, keys);
        }
        if self.mode == Mode::Field {
            // **換字那兩個鍵在框裏按不了，所以框裏那一行要指路**：怎麼換、怎麼
            // 全部換。人還在框裏打「換成什麼」的時候，正是他要問這句話的時候，
            // 所以不能等鍵回到面板之後纔說 `r R`。
            let field = |spec: &[(Key, PlaceCmd)], says: String| {
                self.place_hint(Place::Field, spec)
                    .map(|keys| (keys.into(), says))
            };
            let keys = [
                field(
                    &[(Key::Enter, PlaceCmd::Confirm)],
                    say!("hint.search.go-look"),
                ),
                field(
                    &[
                        (Key::Up, PlaceCmd::MoveLineUp),
                        (Key::Down, PlaceCmd::MoveLineDown),
                    ],
                    say!("hint.search.next-cell"),
                ),
                field(
                    &[(Key::Esc, PlaceCmd::NormalMode)],
                    say!("hint.search.out-of-the-box"),
                ),
            ];
            return Hint::Keys(
                say!("label.panel.search"),
                keys.into_iter().flatten().collect(),
            );
        }
        // Warning: **這一行不拿來預覽**，空出來寫按鍵提示。預覽在正文裏：`jk` 走一步，正文就跳過去、選
        // 區蓋上去（`Editor::show_hit`）。這一行再寫那一處前後的句子就是同一句話說
        // 兩遍，佔掉的正是讀者最需要看見鍵位的那一刻。
        // The search panel is a form, not a list: none of the tree's keys
        // mean anything in it (#419).
        if let Some(side) = self.panel_focus() {
            if self.panel(side).map(|p| p.view()) == Some(crate::sidebar::View::Search) {
                // Warning: **這一行是硬砍的，所以次序就是重要性**。英文界面下整行要
                // 170 欄纔寫得完，所以尾巴一定會被砍掉；最不常用的不許排頭。
                let mut keys: KeyRows = Vec::new();
                // **改稿子的那兩個排最前，而且只在用得上的時候纔畫**：光標不在結果
                // 上就不寫 `r`／`R`。
                //
                // Warning: 不跟着「勾了替換」一起出現，否則站在搜索框上也寫着
                // `r 換這一處`——按下去只換來一句解釋為什麽没反應。鍵不在那裏
                // 的時候就別說它在。
                //
                // Warning: **`u 撤銷` 一個字都不寫**：讀者知道 `u` 是撤銷，它是常駐的。
                // 這一行是硬砍的，常駐的鍵佔着一格就是把別的擠出畫面。
                if self.search().replacing
                    && self.search().field == crate::search_panel::Field::Results
                {
                    // Warning: **`r` 說的是站着的這一行**：檔名那一行上它換整個檔，
                    // 命中那一行上它換那一處。讀者站在哪一行，編輯器自己看得見。
                    match self.search().row() {
                        Some(crate::search_panel::Row::File { .. }) => {
                            keys.push(("r".into(), say!("hint.search.replace-file")));
                        }
                        Some(crate::search_panel::Row::Hit(_)) => {
                            keys.push(("r".into(), say!("hint.search.replace-here")));
                        }
                        None => {}
                    }
                    if !self.search().hits.is_empty() {
                        keys.push(("R".into(), say!("hint.search.replace-all")));
                    }
                }
                // The five switches are pressed by number and walked past —
                // the row that walks is 範圍/找什麼/結果.
                //
                // Warning: **第七行只有走磁碟的範圍下纔畫**。本文件和緩衝區那兩檔只有
                // 六行——無條件寫 `1–7` 的話，按下去的 `7` 什麼都不做也什麼都不說，而
                // 屏幕上寫着它管用。一個寫在
                // 屏幕上、按下去没反應的鍵，讀者只會以為自己記錯了（§5.12.39
                // 那一族）。
                let numbers = match self.search().on_disk() {
                    true => "1–7",
                    false => "1–6",
                };
                keys.push((numbers.into(), say!("hint.search.switches")));
                keys.push(("Enter".into(), say!("hint.search.use-it")));
                keys.push(("q".into(), say!("hint.to-the-text")));
                keys.push((back_to_text_key().into(), say!("hint.sidebar.back-to-text")));
                keys.push(("/".into(), say!("hint.search.new-word")));
                // **站在一個框上纔說得着編輯鍵**。站在結果上它們一個
                // 都不管用，而這一行擠不下說了也用不上的東西。
                //
                // 四對，大小寫並排：`dD 刪除 cC 修改 aA 追加 iI 插入`。大寫那一半管到末尾/管到框首框尾，小寫
                // 管光標底下那一個字。
                if self.search().takes_text() {
                    keys.push(("dD".into(), say!("hint.search.box-delete")));
                    keys.push(("cC".into(), say!("hint.search.box-change")));
                    keys.push(("aA".into(), say!("hint.search.box-append")));
                    keys.push(("iI".into(), say!("hint.search.box-insert")));
                }
                let title = match self.search().replacing {
                    true => say!("label.panel.replace"),
                    false => say!("label.panel.search"),
                };
                return Hint::Keys(title, keys);
            }
        }
        if let Some(side) = self.panel_focus() {
            // **百科是一段文章，`j`/`k` 滾它**。
            // 別的視圖是行的列表，`j` 走下一行——同一個鍵兩件事，所以這一行得說
            // 對是哪一件。
            let walking = match self.panel(side).map(|p| p.view()) {
                // 信息那一格在上面自己答完了，走不到這裏。
                Some(crate::sidebar::View::Info) => say!("hint.sidebar.move"),
                _ => say!("hint.sidebar.move"),
            };
            // 六個鍵一格：`j k` 一行、`J K` 半頁、`g G` 兩頭。只寫 `j k` 的話，
            // 另外四個管用卻没人知道。
            let sidebar = |spec: &[(Key, PlaceCmd)], says: String| {
                self.place_hint(Place::Sidebar, spec)
                    .map(|keys| (keys.into(), says))
            };
            let mut keys: KeyRows = sidebar(WALKING, walking).into_iter().collect();
            if self.panel(side).map(|p| p.view()) == Some(crate::sidebar::View::Links) {
                keys.extend(sidebar(
                    &[(Key::Char('v'), PlaceCmd::ToggleLinksGraph)],
                    say!("hint.sidebar.links-look"),
                ));
            }
            if self.panel(side).map(|p| p.view()) == Some(crate::sidebar::View::Explorer) {
                keys.extend(sidebar(
                    &[
                        (Key::Char('m'), PlaceCmd::DiffMarkEntry),
                        (Key::Char('M'), PlaceCmd::DiffMarkedEntry),
                    ],
                    say!("hint.sidebar.compare"),
                ));
            }
            keys.extend(
                [
                    sidebar(
                        &[(Key::Tab, PlaceCmd::NextSidebarView)],
                        say!("hint.sidebar.other-view"),
                    ),
                    sidebar(
                        &[(Key::Char('w'), PlaceCmd::CycleSidebarWidth)],
                        say!("hint.sidebar.width"),
                    ),
                    Some((back_to_text_key().into(), say!("hint.sidebar.back-to-text"))),
                    sidebar(
                        &[(Key::Char('q'), PlaceCmd::LeaveSidebar)],
                        say!("hint.to-the-text"),
                    ),
                ]
                .into_iter()
                .flatten(),
            );
            return Hint::Keys(say!("hint.sidebar"), keys);
        }
        // **The completion panel open under the caret**: Tab is the key, and
        // where the choice is in the list is the one thing the panel's window
        // cannot show (#418). Below everything else this row says.
        if let Some(hint) = self.completion_hint() {
            return hint;
        }
        // Standing on a footnote reference, the key that shows the note is
        // worth saying: it is the one place `gd` has an answer that the reader
        // could not guess from the page.
        if self.mode == Mode::Normal && self.note_tag_at_cursor().is_some() {
            return Hint::Keys(
                say!("hint.footnote"),
                vec![("gd".into(), say!("hint.footnote.show-or-write"))],
            );
        }
        match self.mode {
            Mode::Ruby if self.ruby_target.is_some() => {
                let prompt = |spec: &[(Key, PlaceCmd)], says: String| {
                    self.place_hint(Place::Prompt, spec)
                        .map(|keys| (keys.into(), says))
                };
                let keys = [
                    prompt(&[(Key::Enter, PlaceCmd::Confirm)], say!("hint.keep-it")),
                    prompt(&[(Key::Esc, PlaceCmd::NormalMode)], say!("hint.cancel")),
                ];
                Hint::Keys(say!("hint.reading"), keys.into_iter().flatten().collect())
            }
            // The one key worth saying inside a cell — without it a person
            // types a value, presses Esc, walks right and types the next.
            Mode::Insert if self.insert_bounds().is_some() => Hint::Keys(
                say!("hint.table.in-a-cell"),
                vec![
                    ("Tab".into(), say!("hint.table.next-cell")),
                    ("S-Tab".into(), say!("hint.table.previous-cell")),
                ],
            ),
            Mode::Normal if self.table_here() => {
                // Three keys, and every one of them is a key the reader could
                // not have guessed: `t` opens the rest of the table's keys,
                // `Tab` is the only motion a table has that the text does not,
                // and `空格 I` puts the row in the sidebar. Not `hjkl`, `c d`,
                // `y Y`, `p` — they are the keys this reader already has in
                // the text, and `t` lists the ones that are not.
                //
                // Warning: **按格移動不在這一行上**：它在 `空格 t T` 底下，這一行再寫
                // 一遍就是把三格裏最貴的一格花在單子上已經有的東西上。
                // **分層那一鍵寫在這一行上**：格子裏 `Enter` 進格內那一層。一個鍵改掉 `hjkl` 的意思而没有一
                // 處說出它，是這個編輯器對自己定的規矩的反面——而它正好是這
                // 一行存在的理由。
                //
                // 只在全窗寫：文檔裏的表没有層可換（`layers_here`）。
                let crossing = match (self.layers_here(), self.table_layer()) {
                    (false, _) => Vec::new(),
                    (true, crate::table::layer::Layer::Whole) => {
                        vec![("Enter".into(), say!("hint.table.into-the-cell"))]
                    }
                    (true, crate::table::layer::Layer::Inside) => {
                        vec![("Esc".into(), say!("hint.table.out-of-the-cell"))]
                    }
                };
                // **標題說的是「鍵在哪」**，同 `TBL.NOR`／`CEL.NOR` 那一欄：在格子
                // 裏的時候這一行的鍵是格子裏的，寫「表格」就少說了一半。
                let where_at = match self.table_layer() == crate::table::layer::Layer::Inside
                    && self.layers_here()
                {
                    true => say!("hint.table.in-a-cell"),
                    false => say!("label.table"),
                };
                Hint::Keys(
                    where_at,
                    [
                        crossing,
                        vec![
                            // 表格組在 `空格 t`。
                            ("\u{2423}t".into(), say!("hint.table.menu")),
                            ("Tab".into(), say!("hint.table.next-cell")),
                            // **這一行的記錄去邊欄**。浮窗那一個是
                            // 小寫的 `空格 i`，與別的四種信息同一條規矩——大寫進邊欄。
                            ("\u{2423}I".into(), say!("hint.table.into-the-sidebar")),
                        ],
                    ]
                    .concat(),
                )
            }
            _ => self.the_way_back_to_the_list(),
        }
    }

    /// **The panel is still open and the keys are in the text** — say how to
    /// get back.
    ///
    /// `Enter` on a result hands the keys to the page and leaves the list
    /// standing there, which is the point: you read the sentence around the
    /// hit in its own context. The row below must not go **blank** at that
    /// moment, with a list of eleven hits on screen and nothing saying how to
    /// walk them or how to get back into it — the half holding the keys owes
    /// the reader the way out.
    ///
    /// Last of all the branches, so it only ever fills a row that would
    /// otherwise be empty: a pending key, a footnote, a table cell all have
    /// more to say from where the cursor is actually standing.
    fn the_way_back_to_the_list(&self) -> Hint {
        if self.mode != Mode::Normal {
            return Hint::Quiet;
        }
        // **浮着一則信息的時候，這一行說怎麽把它送進邊欄、怎麽翻它**。
        //
        // 翻頁那一半只在四個鍵真翻得動它的時候寫（`info_paging_room`，鍵問的也
        // 是這一句），所以這一行寫着的鍵按下去不會翻了正文。兩半是兩句話，用
        // ` · ` 接，同邊欄那一行（`sidebar_keys`）：浮窗的底邊只留數字。
        let paging = self
            .info_paging_room()
            .map(|_| say!("info.page-it", float_paging_keys()));
        if self.info_afloat().is_some() {
            let into = say!("info.into-the-sidebar", self.the_key_into_the_info_panel());
            return Hint::Says(
                [Some(into), paging]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
        }
        if !self.search_panel_is_open() {
            // **邊欄擺着信息、鍵在正文裏**：四個鍵翻的是那一格，同一句話。
            // 搜索那一扇開着的時候讓給它——剛從結果裏回到正文的人要的是回去的路。
            return paging.map_or(Hint::Quiet, Hint::Says);
        }
        let title = match self.search().replacing {
            true => say!("label.panel.replace"),
            false => say!("label.panel.search"),
        };
        // `n N` are the search's next and previous, as bound now.
        let walk = self.normal_hint(&[
            &[NormalCmd::VimSearchNext, NormalCmd::SearchNext],
            &[NormalCmd::VimSearchPrev, NormalCmd::SearchPrev],
        ]);
        let rows = [
            walk.map(|keys| (keys.into(), say!("hint.search.walk-the-hits"))),
            Some((
                back_to_text_key().into(),
                say!("hint.search.back-to-the-list"),
            )),
        ];
        Hint::Keys(title, rows.into_iter().flatten().collect())
    }

    /// The keys that would finish the sequence already begun.
    ///
    /// This is the row's most valuable use: a reader who has pressed `m` and
    /// does not remember what follows it currently has nowhere to look but the
    /// manual, and the editor is sitting there knowing the answer.
    pub(super) fn pending_keys(&self) -> Option<Hint> {
        // **`go`/`gu` 還在等字母，命令行說一句**。
        //
        // Warning: **按下 `o`/`u` 的那一刻 `pending` 就回到了 `None`**，於是 HUD
        // 空了、`g` 那扇菜單也收了——而這兩個鍵恰恰是**還要再打幾個字母才算完**
        // 的。屏幕上一個字都不說話的話，人以為自己回到了 Normal，照 Normal 的習慣按
        // 鍵，而編輯器其實在等他打拼音。`gw` 没有這一族：它一按下去標籤就滿屏幕都是。
        //
        // Warning: **說的是一句話，不是再畫一遍 `g` 那扇菜單**：菜單上那些鍵這時候一個都按不了，而且 `gu` 的候選框一開，兩扇浮窗
        // 疊在同一屏上。這裏走 `Says`，和 vim 的 `d` 等動作同一條路。
        //
        // 標籤亮起來就閉嘴：那時屏幕上全是標籤，自己會說話。
        if let Some(seeking) = self.seeking.as_ref().filter(|s| s.labels.is_empty()) {
            // 打進去的那幾個也跟在後面（「請輸入拼音：don」）。HUD 旁邊那塊牌子寫的是整串 `gudon`，這裏寫的是查詢本身。
            let so_far = match seeking.typed.is_empty() {
                true => String::new(),
                false => format!("：{}", seeking.typed),
            };
            return Some(Hint::Says(match seeking.reading {
                true => say!("seek.ask-reading", so_far),
                false => say!("seek.ask-letters", so_far),
            }));
        }
        // **A group's menu is its own rows** (step 3 of the keymap plan,
        // `groups.rs`), with the reader's keys laid over them, read off the
        // same key tree the keys run on (`keymap.rs`).
        if let Some((title, rows)) = self.tree_menu() {
            return Some(Hint::Keys(title, rows));
        }
        if self.pending.group().is_some() {
            return None;
        }
        let keys = match self.pending {
            // 撤銷已經斷了，剩下那個 `u` 吞不吞都行——没什麽要提示的。
            Pending::UndoBreak | Pending::Literal(_) => return None,
            // 範圍寫反了那一問自己把鍵寫在句子裏（「y 對調着改、n 不動」），所以
            // 這一行不必再畫一張鍵表。
            Pending::SwapRange => return None,
            Pending::None => {
                // A count on its own is a sequence too — `10` is waiting for
                // the key it applies to, so it gets a panel like `空格` and `g`.
                //
                // Warning: **It reads `count`, not `operator_count`.**
                // `operator_count` is only filled while a vim operator is
                // waiting — asked here, a bare count would match nothing, and
                // typing `10` would put a `10` in the HUD and say nothing else.
                let n = self.count?;
                let count = n.to_string();
                let mut rows: KeyRows = Self::COUNT_KEYS
                    .iter()
                    .filter_map(|(slots, what)| {
                        let keys = self.normal_hint(slots)?;
                        Some((keys.into(), crate::messages::say(what, &[&count])))
                    })
                    .collect();
                // Everything else a count goes in front of.
                rows.push(("…".into(), say!("hint.count.otherwise", count)));
                return Some(Hint::Keys(say!("hint.count.title", n), rows));
            }
            // **A vim operator is waiting** (#429): one line rather than a
            // panel, because what it is waiting for is the whole vocabulary of
            // motions and the reader knows them — what they need to be told is
            // that the editor is still holding the `d`.
            Pending::VimOperator { op, first } => {
                // The `g` operators are spelled with their `g`: a half-typed
                // `gqg` reads `gqg`, not 「qg」.
                let op = match op {
                    'q' | 'w' | 'u' | 'U' | '~' => format!("g{op}"),
                    '#' => String::from("gc"),
                    'Z' => String::from("zf"),
                    other => other.to_string(),
                };
                return Some(Hint::Says(match first {
                    None => say!("hint.vim-operator", op, Self::vim_motion_list()),
                    Some(f) => say!("hint.vim-operator-more", op, f),
                }));
            }
            Pending::Find(_) => (
                say!("hint.find"),
                vec![("".into(), say!("hint.type-a-character"))],
            ),
            Pending::Replace => (
                say!("hint.overwrite"),
                vec![("".into(), say!("hint.type-a-character-to-overwrite"))],
            ),
            Pending::Confirm => (
                say!("hint.confirm.title"),
                Self::said(Self::CONFIRM_KEYS.iter().copied()),
            ),
            // **每一格裝着什麼，就畫什麼**，同 helix。
            //
            // 說明——「a–z 哪一個」——回答不了任何人的問題：a 是哪一個？哪一個
            // 什麼？helix 的答案是不解釋，直接把格子裏存着的
            // 那段字印在右邊（`Info::from_registers`，寬 30），於是「a 是一個
            // 存東西的格子」不必說，看一眼就知道了。**空的格子不列**，所以一個都
            // 没存過的時候這張表上只有 `#` 一行。
            //
            // Warning: `#` 不是格子，是問題的答案（見 `edits::recall`），所以它没有內容
            // 可印，只能寫一句說明，也只有它一行是說明。它排在最後。
            Pending::Register => {
                let mut named: Vec<&char> = self.registers.keys().collect();
                named.sort();
                let mut rows: KeyRows = named
                    .into_iter()
                    .map(|name| {
                        (
                            name.to_string().into(),
                            Self::register_preview(&self.held(*name)),
                        )
                    })
                    .collect();
                rows.push(("#".into(), say!("hint.register.hash")));
                (say!("hint.register.title"), rows)
            }
            // **Each step lists what it takes** (helix's `m` group). A line
            // saying 「type a bracket」 tells the reader there is a choice and
            // not what it is; helix lists the pairs and the
            // objects, and so does this. The object list is the same
            // everywhere, code rows included — a Markdown file has code in
            // its fences.
            Pending::MatchPair { around } => (
                match around {
                    true => say!("hint.match.around"),
                    false => say!("hint.match.inside"),
                },
                Self::object_rows(),
            ),
            // Under the vim keymap the keys are vim-surround's, and the rows
            // are drawn from the table its code reads (`surround::KEYS`).
            Pending::Surround => {
                // `Enter` sits above the "any other character" row: it is a
                // key with its own meaning, not one more pair.
                let mut rows = match self.keymap_rules().vim_surround {
                    true => super::surround::put_rows(),
                    false => Self::made_rows(),
                };
                rows.insert(rows.len() - 1, ("Enter".into(), say!("hint.pair.lines")));
                (say!("hint.match.surround"), rows)
            }
            Pending::SurroundOff if self.keymap_rules().vim_surround => {
                (say!("hint.match.take-off"), super::surround::off_rows())
            }
            Pending::SurroundOff => (
                say!("hint.match.take-off"),
                Self::pair_rows(&[("m", "hint.obj.nearest-pair"), ("k", "hint.obj.markup")]),
            ),
            Pending::SurroundFrom if self.keymap_rules().vim_surround => {
                (say!("hint.change"), super::surround::off_rows())
            }
            Pending::SurroundFrom => (
                say!("hint.change"),
                Self::pair_rows(&[("m", "hint.obj.nearest-pair")]),
            ),
            Pending::SurroundTo(_) if self.keymap_rules().vim_surround => {
                (say!("hint.change-to"), super::surround::put_rows())
            }
            Pending::SurroundTo(_) => (say!("hint.change-to"), Self::made_rows()),
            Pending::Mark => (
                say!("hint.mark.set-here"),
                vec![("a–z".into(), say!("hint.mark.name-it"))],
            ),
            // **哪幾個字母記過位置，分別記在哪**（同 `"` 那一張）。
            //
            // 一個標記存的是位置而不是文字，所以右邊印的是「檔名 第幾行」。這一層
            // 與 `"` 共用 a–z 這一套名字卻是兩本帳：`"a` 裝的是一段話，`' a` 記的
            // 是一個地方。
            //
            // Warning: **一個都没記過的時候也要畫出一行來。** 空的 `Body::Keys` 畫不出
            // 框（`panel.rs` 直接回 `None`），而按了 `'` 屏幕上什麽都不出，讀起來
            // 就是「這個鍵壞了」。
            Pending::Recall => {
                let named = self.every_mark();
                let rows: KeyRows = match named.is_empty() {
                    true => vec![("".into(), say!("hint.mark.none-yet"))],
                    false => named
                        .into_iter()
                        .map(|(name, spot)| (name.to_string().into(), self.mark_place(&spot)))
                        .collect(),
                };
                (say!("hint.mark.go-back"), rows)
            }
            // The groups, answered above.
            _ => return None,
        };
        Some(Hint::Keys(keys.0, keys.1))
    }

    /// **What the half-pressed key can be finished with** — the which-key
    /// panel's whole content: a title, and each key with what it does.
    ///
    /// The same answer the command row has always had; it is a panel now because a
    /// row holds four of these and `空格` has fourteen.
    /// **Where one mark points**, for the panel that lists them.
    ///
    /// A mark in a file knows its path and line without opening anything; one
    /// in a scratch buffer has to ask the buffer, and the buffer may be gone
    /// (`go_to_mark` says so too, in its own words).
    fn mark_place(&self, spot: &Spot) -> String {
        match spot {
            Spot::InFile(path, line, _) => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                say!("hint.mark.at", name, line + 1)
            }
            Spot::InBuffer(id, pos) => match self.buffer_with(*id) {
                Some(i) => {
                    let buffer = &self.buffers[i];
                    let rope = buffer.rope();
                    let line = rope.char_to_line((*pos).min(rope.len_chars()));
                    say!("hint.mark.at", buffer.display_name(), line + 1)
                }
                None => say!("hint.mark.gone"),
            },
        }
    }

    /// **One line of what a register holds**, for the panel that lists them.
    ///
    /// A yank is whole paragraphs as often as it is a word, and the panel is a
    /// thing you glance at beside your writing, so what goes in the right
    /// column is a *sample*: every run of whitespace becomes one space, and
    /// what is left is cut at twelve 漢字 with a `…` to say there is more.
    ///
    /// Warning: Cut by **grapheme**, not by `char`: `Warning: ` is two `char` and one
    /// two-cell glyph, and a cut between them leaves a stray VS16 in the box.
    fn register_preview(text: &str) -> String {
        const ROOM: usize = 24;
        let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if yumete_cjk::str_width(&one_line) <= ROOM {
            return one_line;
        }
        let mut out = String::new();
        let mut wide = 0usize;
        for g in yumete_cjk::graphemes(&one_line) {
            let w = yumete_cjk::grapheme_width(g);
            // The `…` is in the budget from the first cell, because the whole
            // point of it is that it must fit.
            if wide + w > ROOM - 1 {
                break;
            }
            out.push_str(g);
            wide += w;
        }
        out.push('…');
        out
    }

    /// **Keys are still being waited for**: a count, a `g`, an operator, a
    /// register's name, whatever the hint row would speak of. `Esc` then
    /// cancels them and means nothing more.
    pub fn is_waiting_for_keys(&self) -> bool {
        self.pending_keys().is_some()
    }

    /// **Whether `key` is a letter the open surround menu lists** (`m`, `k`,
    /// `t`, `f`, `b` …): the front end gives it to the editor rather than to
    /// the input method, which would read it as the first letter of a code.
    /// Only a surround's wait has letters in its menu that name things; after
    /// `f` and `r` every letter is text.
    pub fn takes_as_a_menu_entry(&self, key: Key) -> bool {
        let Key::Char(c) = key else { return false };
        let waits = matches!(
            self.pending,
            Pending::Surround
                | Pending::SurroundOff
                | Pending::SurroundFrom
                | Pending::SurroundTo(_)
        );
        if !waits || !c.is_ascii_alphabetic() {
            return false;
        }
        let mut buf = [0; 4];
        let c: &str = c.encode_utf8(&mut buf);
        self.pending_menu()
            .is_some_and(|(_, rows)| rows.iter().any(|(keys, _)| keys.split(' ').any(|k| k == c)))
    }

    pub fn pending_menu(&self) -> Option<(String, KeyRows)> {
        match self.pending_keys()? {
            Hint::Keys(title, keys) => Some((title, keys)),
            _ => None,
        }
    }
}
