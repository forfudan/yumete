//! The grey guess after the caret (`ghost.rs`): when one may be asked for,
//! what the prompt holds, the keys that take it, what puts it away, and where
//! it stands on the page.

use super::*;
use crate::drawn::Ink;
use crate::editor::ghost::{GHOST_PROMPT_CHARS, GHOST_SUFFIX_CHARS};

/// `text` in a fresh editor, in Insert at the end of `line`.
fn writing_at_end_of(text: &str, line: usize) -> Editor {
    let mut ed = typed(text);
    let rope = ed.current_buffer().rope();
    let end = rope.line_to_char(line) + crate::motion::line_text(rope, line).chars().count();
    ed.point_at(end);
    press(&mut ed, "i");
    assert_eq!(ed.mode(), Mode::Insert);
    assert_eq!(ed.cursor(), end, "the caret at the end of line {line}");
    ed
}

/// The guess's run on the caret's line, if one is drawn.
fn drawn_guess(ed: &Editor) -> Option<(usize, String)> {
    ed.drawn_runs_on_line(ed.cursor_line())
        .into_iter()
        .find(|run| run.ink == Ink::Ghost)
        .map(|run| (run.column, run.text))
}

fn asks(ed: &Editor) -> bool {
    ed.ghost_request(GHOST_PROMPT_CHARS, None).is_some()
}

#[test]
fn a_guess_is_asked_for_at_the_end_of_the_writing() {
    let ed = writing_at_end_of("今天的風很大。", 0);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).expect("may ask");
    assert_eq!(ask.prompt, "今天的風很大。");
    assert_eq!((ask.from, ask.after.as_str()), (0, ""));
    assert_eq!(ask.key, ed.ghost_key());
}

#[test]
fn not_outside_insert_mode() {
    let ed = typed("今天的風很大。");
    assert!(!asks(&ed));
}

#[test]
fn not_in_the_middle_of_a_line() {
    let mut ed = writing_at_end_of("今天的風很大。", 0);
    ed.on_key(Key::Left);
    assert!(!asks(&ed));
}

/// Closing marks and spaces after the caret still leave it at the end of
/// the writing.
#[test]
fn before_closing_marks_and_spaces() {
    let mut ed = writing_at_end_of("他說：「明天見。」 ", 0);
    ed.on_key(Key::Left);
    ed.on_key(Key::Left);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).expect("may ask");
    assert_eq!(ask.after, "」 ");
    assert_eq!(ask.prompt, "他說：「明天見。");
}

#[test]
fn not_on_a_line_with_nothing_before_the_caret() {
    let mut ed = writing_at_end_of("今天的風很大。", 0);
    ed.on_key(Key::Enter);
    assert!(!asks(&ed), "an empty line");
    let ed = writing_at_end_of("前文。\n\u{3000}\u{3000}", 1);
    assert!(!asks(&ed), "only full-width spaces");
}

#[test]
fn not_in_front_matter() {
    let text = "---\ntitle: 一個題目\n---\n正文從這裏開始。\n";
    assert!(!asks(&writing_at_end_of(text, 1)), "YAML");
    assert!(asks(&writing_at_end_of(text, 3)), "the writing under it");
    let text = "+++\ntitle = \"一個題目\"\n+++\n正文從這裏開始。\n";
    assert!(!asks(&writing_at_end_of(text, 1)), "TOML");
    assert!(asks(&writing_at_end_of(text, 3)), "the writing under it");
}

#[test]
fn not_in_code() {
    let text = "```\nlet a = 1;\n```\n\n然後是正文。\n";
    assert!(!asks(&writing_at_end_of(text, 1)), "a fence");
    assert!(asks(&writing_at_end_of(text, 4)));
    let text = "前文。\n\n    let a = 1;\n";
    assert!(!asks(&writing_at_end_of(text, 2)), "indented as code");
    let text = "前文。\n    接着前文寫。\n";
    assert!(
        asks(&writing_at_end_of(text, 1)),
        "an indented line going on a paragraph is the paragraph's"
    );
    assert!(
        !asks(&writing_at_end_of("用 `let a", 0)),
        "a code span being typed"
    );
    assert!(asks(&writing_at_end_of("用 `let` 寫", 0)), "after one");
}

#[test]
fn not_in_maths() {
    let text = "$$\na + b\n$$\n";
    assert!(!asks(&writing_at_end_of(text, 1)), "a block");
    assert!(
        !asks(&writing_at_end_of("設 $x + 1", 0)),
        "a formula being typed"
    );
    assert!(asks(&writing_at_end_of("設 $x$ 為", 0)), "after one");
}

#[test]
fn not_in_a_table() {
    let text = "| 甲 | 乙 |\n| --- | --- |\n| 一 | 二 |\n";
    assert!(!asks(&writing_at_end_of(text, 2)));
}

#[test]
fn not_with_many_carets() {
    let mut ed = typed("第一行寫完了。\n第二行寫完了。");
    press(&mut ed, "C");
    assert!(ed.has_many_selections(), "the fixture has two");
    press(&mut ed, "A");
    assert_eq!(ed.mode(), Mode::Insert);
    assert!(!asks(&ed));
}

/// `[^` in a document with footnotes opens the reference panel by itself.
fn with_the_panel_open() -> Editor {
    let mut ed = writing_at_end_of("正文[^甲]。\n\n[^甲]: 一條註。\n", 0);
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    press(&mut ed, "[^");
    assert!(ed.completion_panel().is_some(), "the panel opens");
    ed
}

#[test]
fn not_while_the_completion_panel_is_open() {
    let ed = with_the_panel_open();
    assert!(!asks(&ed));
}

#[test]
fn the_prompt_goes_back_by_whole_paragraphs() {
    let text = "第一段寫完。\n\n第二段也寫完。\n\n第三段";
    let ed = writing_at_end_of(text, 4);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap();
    assert_eq!((ask.from, ask.prompt.as_str()), (0, text));
}

#[test]
fn the_prompt_stops_at_a_heading_and_takes_it() {
    let text = "前言。\n\n# 第一章\n\n頭一段。\n第二行";
    let ed = writing_at_end_of(text, 5);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap();
    assert_eq!(ask.prompt, "# 第一章\n\n頭一段。\n第二行");
    let ed = writing_at_end_of("前言。\n\n# 標題\n緊接着標題", 3);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap();
    assert_eq!(ask.prompt, "# 標題\n緊接着標題");
}

#[test]
fn the_prompt_takes_no_front_matter() {
    let ed = writing_at_end_of("---\ntitle: 題目\n---\n正文", 3);
    assert_eq!(
        ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap().prompt,
        "正文"
    );
}

#[test]
fn the_prompt_takes_only_the_paragraphs_that_fit() {
    let text = "一二三四五。\n\n六七八九十。\n\n甲乙丙";
    let ed = writing_at_end_of(text, 4);
    let ask = ed.ghost_request(12, None).unwrap();
    assert_eq!(ask.prompt, "六七八九十。\n\n甲乙丙");
    assert_eq!(ask.from, 8);
}

/// A paragraph longer than the cap is cut from the end, at a start that
/// stays put while the writer types on.
#[test]
fn a_long_paragraph_is_cut_at_a_start_that_stays() {
    let mut ed = writing_at_end_of("一二三四五六七八九十甲乙", 0);
    let ask = ed.ghost_request(8, None).unwrap();
    assert_eq!((ask.from, ask.prompt.as_str()), (4, "五六七八九十甲乙"));
    ed.on_key(Key::Char('丙'));
    let one = ed.ghost_request(8, None).unwrap();
    ed.on_key(Key::Char('丁'));
    let two = ed.ghost_request(8, None).unwrap();
    assert_eq!(one.from, two.from, "one more character, the same start");
    assert!(two.prompt.chars().count() <= 8);
    assert!(two.prompt.ends_with("丙丁"));
}

#[test]
fn a_cut_paragraph_starts_at_a_sentence_when_one_is_near() {
    let ed = writing_at_end_of("一二三四五。六七八九十", 0);
    let ask = ed.ghost_request(8, None).unwrap();
    assert_eq!(ask.prompt, "六七八九十");
}

/// The model writing the closer that already stands after the caret does
/// not get it written twice.
#[test]
fn taking_a_guess_does_not_double_the_closer() {
    let mut ed = writing_at_end_of("她說：「」", 0);
    ed.on_key(Key::Left);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).expect("may ask");
    assert!(ed.offer_ghost(&ask, "走吧。」她轉身走了。"));
    ed.on_key(Key::Tab);
    assert_eq!(ed.current_buffer().text(), "她說：「走吧。」");
}

#[test]
fn an_answer_is_cut_and_drawn_for_the_state_it_was_asked_for() {
    let mut ed = writing_at_end_of("今天", 0);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap();
    assert!(ed.offer_ghost(&ask, "的風很大。後來下起雨。\n下一段"));
    assert_eq!(ed.ghost(), Some("的風很大。"));
    assert_eq!(drawn_guess(&ed), Some((2, "的風很大。".to_string())));
}

#[test]
fn a_late_answer_is_dropped() {
    let mut ed = writing_at_end_of("今天", 0);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap();
    ed.on_key(Key::Char('的'));
    assert!(!ed.offer_ghost(&ask, "風很大。"));
    assert_eq!(ed.ghost(), None);
}

#[test]
fn tab_writes_the_whole_guess_in() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大，吹得窗響。");
    ed.on_key(Key::Tab);
    assert_eq!(ed.current_buffer().text(), "今天的風很大，吹得窗響。");
    assert_eq!(ed.ghost(), None);
    assert_eq!(ed.cursor(), 12);
    // One undo step with what else was typed in the session, as typing is.
    ed.on_key(Key::Esc);
    press(&mut ed, "u");
    assert_eq!(ed.current_buffer().text(), "今天");
}

#[test]
fn the_arrow_writes_in_one_clause_and_keeps_the_rest() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大，吹得窗響。");
    ed.on_key(Key::Right);
    assert_eq!(ed.current_buffer().text(), "今天的風很大，");
    assert_eq!(ed.ghost(), Some("吹得窗響。"));
    assert_eq!(drawn_guess(&ed), Some((7, "吹得窗響。".to_string())));
    ed.on_key(Key::Right);
    assert_eq!(ed.current_buffer().text(), "今天的風很大，吹得窗響。");
    assert_eq!(ed.ghost(), None);
}

#[test]
fn typing_the_guess_keeps_the_rest() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.on_key(Key::Char('的'));
    assert_eq!(ed.current_buffer().text(), "今天的");
    assert_eq!(ed.ghost(), Some("風很大。"));
    ed.on_key(Key::Char('風'));
    assert_eq!(ed.ghost(), Some("很大。"));
    ed.on_key(Key::Char('不'));
    assert_eq!(ed.current_buffer().text(), "今天的風不");
    assert_eq!(ed.ghost(), None, "a character it did not guess");
}

#[test]
fn typing_the_whole_guess_leaves_none() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("好");
    ed.on_key(Key::Char('好'));
    assert_eq!(ed.ghost(), None);
}

#[test]
fn any_other_key_puts_it_away_and_does_its_job() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.on_key(Key::Backspace);
    assert_eq!(ed.current_buffer().text(), "今");
    assert_eq!(ed.ghost(), None);

    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.on_key(Key::Esc);
    assert_eq!(ed.mode(), Mode::Normal);
    assert_eq!(ed.current_buffer().text(), "今天");
    assert_eq!(ed.ghost(), None);
}

/// Put away, it stays away: walking off its anchor and back does not bring
/// it back, and `Tab` is `Tab` again.
#[test]
fn a_guess_put_away_does_not_come_back() {
    let keys = |ed: &mut Editor| {
        ed.on_key(Key::Left);
        ed.on_key(Key::Right);
        ed.on_key(Key::Tab);
    };
    let mut plain = writing_at_end_of("今天", 0);
    keys(&mut plain);
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    keys(&mut ed);
    assert_eq!(ed.ghost(), None);
    assert_eq!(ed.current_buffer().text(), plain.current_buffer().text());
}

#[test]
fn a_commit_of_its_own_characters_carries_it_on() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.insert_committed("的風");
    assert_eq!(ed.current_buffer().text(), "今天的風");
    assert_eq!(ed.ghost(), Some("很大。"));
    assert_eq!(drawn_guess(&ed), Some((4, "很大。".to_string())));
    ed.insert_committed("不");
    assert_eq!(ed.ghost(), None, "a commit it did not guess");
}

#[test]
fn a_click_or_an_edit_it_was_not_made_for_puts_it_away() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.point_at(2);
    assert_eq!(ed.ghost(), None, "a click, even on its own anchor");

    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.current_buffer_mut().insert(0, "早上").unwrap();
    assert_eq!(ed.ghost(), None, "an edit it was not made for");
}

/// The panel has the keys first, and a guess does not stand beside it.
#[test]
fn the_completion_panel_comes_first() {
    let mut ed = with_the_panel_open();
    ed.set_ghost("甲]");
    assert_eq!(ed.ghost(), None, "not drawn under the panel");
    let before = ed.current_buffer().text();
    ed.on_key(Key::Tab);
    assert_ne!(ed.current_buffer().text(), before, "the panel took Tab");
    assert!(ed.ghost.is_none(), "and the guess is gone");
}

#[test]
fn a_panel_opening_puts_it_away() {
    let mut ed = writing_at_end_of("正文\n\n[^甲]: 一條註。\n", 0);
    ed.set_auto_pairs(crate::editor::AutoPairs::Off);
    ed.set_ghost("[^甲]。");
    press(&mut ed, "[");
    assert_eq!(ed.ghost(), Some("^甲]。"));
    press(&mut ed, "^");
    assert!(ed.completion_panel().is_some());
    assert!(ed.ghost.is_none());
}

#[test]
fn the_caret_stands_before_the_guess() {
    let mut ed = writing_at_end_of("今天", 0);
    let column = ed.cursor_visual_column();
    ed.set_ghost("的風很大。");
    assert_eq!(ed.cursor_visual_column(), column);
    let width = 40;
    ed.set_wrap_width(width);
    let at = ed.with_bare_measure(width, |rope, m| crate::wrap::position(rope, 2, m));
    assert_eq!(
        (at.index_in_line, at.column),
        (0, 4),
        "after 今天, before 的"
    );
    // A candidate at the same anchor was typed, so the caret is past it.
    ed.set_candidate(vec![(0, 2, "候".to_string())]);
    let runs: Vec<Ink> = ed.drawn_runs_on_line(0).iter().map(|r| r.ink).collect();
    assert_eq!(runs, vec![Ink::Typed, Ink::Ghost]);
    let at = ed.with_bare_measure(width, |rope, m| crate::wrap::position(rope, 2, m));
    assert_eq!(at.column, 6, "past the candidate, still before the guess");
}

/// A run never breaks onto the next row, so a wrapped page draws the part of
/// the guess that fits on the caret's row, a cell short of the edge.
#[test]
fn a_wrapped_page_draws_what_fits_on_the_row() {
    let mut ed = writing_at_end_of("一二三四五六七八", 0);
    ed.set_wrap_width(20);
    ed.set_ghost("甲乙丙丁戊己");
    assert_eq!(drawn_guess(&ed), Some((8, "甲".to_string())));
    let rows = ed.with_bare_measure(20, |rope, m| crate::wrap::rows_of_line_for_test(rope, 0, m));
    assert_eq!(rows, vec![(0, 8)], "one row, and none opened for the caret");
    assert_eq!(ed.ghost(), Some("甲乙丙丁戊己"), "the guess is whole");
}

/// What is not drawn is not written: `Tab` takes the part on the row, and
/// the rest is drawn once the caret is on the next.
#[test]
fn tab_writes_only_what_is_drawn() {
    let mut ed = writing_at_end_of("一二三四五六七八", 0);
    ed.set_wrap_width(20);
    ed.set_ghost("甲乙丙丁戊己");
    ed.on_key(Key::Tab);
    assert_eq!(ed.current_buffer().text(), "一二三四五六七八甲");
    assert_eq!(ed.ghost(), Some("乙丙丁戊己"), "the rest is kept");
    ed.on_key(Key::Char('乙'));
    assert_eq!(ed.ghost(), Some("丙丁戊己"));
    let (_, shown) = drawn_guess(&ed).expect("drawn on the caret's new row");
    assert!(
        "丙丁戊己".starts_with(&shown) && !shown.is_empty(),
        "{shown}"
    );
}

/// `→` stops at the end of what is drawn when the clause mark is past it.
#[test]
fn the_arrow_writes_only_what_is_drawn() {
    let mut ed = writing_at_end_of("一二三四五六", 0);
    ed.set_wrap_width(20);
    ed.set_ghost("甲乙丙丁，戊");
    assert_eq!(drawn_guess(&ed), Some((6, "甲乙丙".to_string())));
    ed.on_key(Key::Right);
    assert_eq!(ed.current_buffer().text(), "一二三四五六甲乙丙");
    assert_eq!(ed.ghost(), Some("丁，戊"));
}

/// `.` writes what the guess wrote, not `Tab` or `→` again: there is no
/// guess to take where it is played.
#[test]
fn dot_repeats_the_text_a_guess_wrote() {
    for (key, want) in [
        (
            Key::Tab,
            "今天的風很大，吹得窗響。\n明天的風很大，吹得窗響。",
        ),
        (Key::Right, "今天的風很大，\n明天的風很大，"),
    ] {
        let mut ed = typed("今天\n明天");
        ed.point_at(0);
        press(&mut ed, "A");
        assert_eq!(ed.mode(), Mode::Insert);
        ed.set_ghost("的風很大，吹得窗響。");
        ed.on_key(key);
        ed.on_key(Key::Esc);
        press(&mut ed, "j.");
        assert_eq!(ed.current_buffer().text(), want, "{key:?}");
    }
}

#[test]
fn nothing_fits_nothing_is_drawn_and_tab_is_tab() {
    let mut ed = writing_at_end_of("一二三四五六七八九", 0);
    ed.set_wrap_width(20);
    ed.set_ghost("甲乙");
    assert_eq!(drawn_guess(&ed), None);
    ed.on_key(Key::Tab);
    assert!(!ed.current_buffer().text().contains('甲'));
}

/// Down the column the guess takes rows of its own after the caret.
#[test]
fn the_caret_stands_before_the_guess_in_vertical() {
    let mut ed = typed("春夏秋冬");
    ed.execute(":vertical").unwrap();
    ed.point_at(4);
    press(&mut ed, "i");
    assert_eq!((ed.mode(), ed.cursor()), (Mode::Insert, 4));
    let slot = ed.zong_position().slot;
    ed.set_ghost("甲乙");
    assert_eq!(
        drawn_guess(&ed),
        Some((4, "甲乙".to_string())),
        "drawn whole"
    );
    assert_eq!(
        ed.zong_position().slot,
        slot,
        "the caret on the guess's first row"
    );
    ed.on_key(Key::Down);
    assert_eq!(
        ed.current_buffer().text(),
        "春夏秋冬甲乙",
        "↓ takes it down the column"
    );
}

#[test]
fn no_guess_is_drawn_outside_insert() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    ed.mode = Mode::Normal;
    assert_eq!(drawn_guess(&ed), None);
}

#[test]
fn not_while_a_guess_stands() {
    let mut ed = writing_at_end_of("今天", 0);
    ed.set_ghost("的風很大。");
    assert!(!asks(&ed), "the guess is the answer");
    ed.on_key(Key::Char('的'));
    assert!(!asks(&ed), "and still is, typed through");
    ed.clear_ghost();
    assert!(asks(&ed));
}

/// `:ghost-text` flips the asking after a pause, `on` and `off` set it, the
/// menu says which it is, and turning it off puts a guess away.
#[test]
fn the_command_turns_the_asking_on_and_off() {
    let mut ed = writing_at_end_of("今天的風很大。", 0);
    assert!(!ed.ghost_text_on(), "off out of the box");
    ed.execute(":ghost-text").unwrap();
    assert!(ed.ghost_text_on());
    assert_eq!(ed.switch_state(":ghost-text"), Some(true));
    ed.execute(":ghost-text on").unwrap();
    assert!(ed.ghost_text_on(), "on stays on");
    ed.set_ghost("吹得窗響。");
    ed.execute(":ghost-text off").unwrap();
    assert!(!ed.ghost_text_on());
    assert_eq!(ed.ghost(), None, "no guess outlives the switch");
    assert_eq!(ed.switch_state(":ghost-text"), Some(false));
}

/// The setting turned off, as the settings panel or a reload does, puts a
/// guess away as the command does.
#[test]
fn the_setting_turned_off_puts_a_guess_away() {
    let mut ed = writing_at_end_of("今天的風很大。", 0);
    ed.set_ghost_text_on(true);
    ed.set_ghost("吹得窗響。");
    ed.set_ghost_text_on(false);
    assert_eq!(ed.ghost(), None);
}

/// `ghost_text_ask`, bound in `[keys.insert]`, leaves a wish for the front
/// end, taken once; it types nothing and asks whether the switch is on or not.
#[test]
fn a_key_bound_to_the_action_wishes_for_a_guess() {
    let mut ed = writing_at_end_of("今天的風很大。", 0);
    ed.set_insert_aliases(
        [("C-l".to_string(), "ghost_text_ask".to_string())]
            .into_iter()
            .collect(),
    );
    assert!(!ed.take_ghost_wish());
    ed.on_key(Key::Ctrl('l'));
    assert!(ed.take_ghost_wish());
    assert!(!ed.take_ghost_wish(), "taken once");
    assert_eq!(ed.current_buffer().text(), "今天的風很大。");
    assert!(asks(&ed), "and the state still may be asked about");
}

/// The text after the caret, for a model that fills in the middle: only
/// when asked for.
fn suffix_of(text: &str, line: usize, max: usize) -> Option<String> {
    let ed = writing_at_end_of(text, line);
    ed.ghost_request(GHOST_PROMPT_CHARS, Some(max))
        .expect("may ask")
        .suffix
}

#[test]
fn no_suffix_is_read_unless_asked_for() {
    let ed = writing_at_end_of("第一行寫在這裏\n第二行。", 0);
    let ask = ed.ghost_request(GHOST_PROMPT_CHARS, None).unwrap();
    assert_eq!(ask.suffix, None);
}

/// The rest of the paragraph and the paragraphs after it, up to a heading,
/// which does not go in.
#[test]
fn the_suffix_runs_to_the_next_heading() {
    let text = "第一行寫在這裏\n第二行接着寫。\n\n另一段落。\n\n## 下一節\n\n不在其中。";
    assert_eq!(
        suffix_of(text, 0, GHOST_SUFFIX_CHARS).as_deref(),
        Some("\n第二行接着寫。\n\n另一段落。")
    );
    assert_eq!(
        suffix_of("正文寫到這裏\n# 標題\n下面。", 0, GHOST_SUFFIX_CHARS).as_deref(),
        Some("")
    );
    assert_eq!(
        suffix_of("最後一行", 0, GHOST_SUFFIX_CHARS).as_deref(),
        Some(""),
        "nothing after the caret"
    );
}

#[test]
fn the_suffix_starts_with_what_closes_after_the_caret() {
    let mut ed = writing_at_end_of("她說：「」\n下一行。", 0);
    ed.on_key(Key::Left);
    let ask = ed
        .ghost_request(GHOST_PROMPT_CHARS, Some(GHOST_SUFFIX_CHARS))
        .unwrap();
    assert_eq!(ask.suffix.as_deref(), Some("」\n下一行。"));
}

/// Over the cap, whole paragraphs while they fit; the caret's own one cut.
#[test]
fn the_suffix_takes_the_paragraphs_that_fit() {
    let text = "開頭\n\n甲乙丙丁。\n\n戊己庚辛壬癸。";
    assert_eq!(suffix_of(text, 0, 10).as_deref(), Some("\n\n甲乙丙丁。"));
    let text = "開頭\n一二三四五六七八九十";
    assert_eq!(suffix_of(text, 0, 5).as_deref(), Some("\n一二三四"));
}
