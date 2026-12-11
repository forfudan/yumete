//! Ghost text against a fake `llama-server` and a fake Ollama: a pause asks,
//! the answer is drawn, `Tab` takes it; nothing is asked under a code being
//! composed; a key during the request drops its answer; a key bound to
//! `ghost_text_ask` asks without the pause; an unreachable server is said
//! once; an answer is kept and given again without asking; the text after
//! the caret goes when `infill` says.

use super::*;
use crate::ghost_text::{answer_at_once, Ghosts};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The worker and its desk are one for the process: these tests take turns.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

const PAUSE: u64 = 60;

/// A server that answers every request with `body` as `/completion`
/// would, after `delay`, and hands over the body of each request it read,
/// and its first line.
struct Fake {
    endpoint: String,
    bodies: mpsc::Receiver<String>,
    lines: mpsc::Receiver<String>,
}

fn fake(body: &'static str, delay: Duration, chunked: bool) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().unwrap().port();
    let (tell, bodies) = mpsc::channel();
    let (tell_line, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let (line, request) = read_request(&mut stream);
            if tell.send(request).is_err() || tell_line.send(line).is_err() {
                break;
            }
            std::thread::sleep(delay);
            let answer = match chunked {
                false => format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                ),
                true => {
                    let half = body.char_indices().nth(body.chars().count() / 2).map_or(0, |(at, _)| at);
                    let (a, b) = body.split_at(half);
                    format!(
                        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
                        a.len(),
                        b.len()
                    )
                }
            };
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    Fake {
        endpoint: format!("http://127.0.0.1:{port}"),
        bodies,
        lines,
    }
}

/// A request's first line and its body, read by its `Content-Length`.
fn read_request(stream: &mut std::net::TcpStream) -> (String, String) {
    let mut got = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&got[..at]).to_ascii_lowercase();
            let length: usize = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0);
            if got.len() >= at + 4 + length {
                let line = head.lines().next().unwrap_or("").to_string();
                let body = String::from_utf8_lossy(&got[at + 4..at + 4 + length]).into_owned();
                return (line, body);
            }
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return (String::new(), String::new()),
            Ok(n) => got.extend_from_slice(&buf[..n]),
        }
    }
}

/// `text` written in a fresh Markdown editor, in Insert at its end.
fn writing(text: &str) -> Editor {
    let mut editor = Editor::new();
    editor.execute(":syntax markdown").unwrap();
    editor.on_key(Key::Char('i'));
    for c in text.chars() {
        editor.on_key(Key::Char(c));
    }
    // Out and back in at the line's end, so no completion panel stands.
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('A'));
    assert_eq!(editor.mode(), Mode::Insert);
    editor
}

fn config_for(endpoint: &str, on: bool) -> Config {
    let mut config = Config::default();
    config.ghost_text.on = on;
    config.ghost_text.endpoint = endpoint.to_string();
    config.ghost_text.pause = PAUSE as usize;
    config
}

/// The keys go still, and the pause runs out.
fn pause(ghosts: &mut Ghosts) {
    ghosts.heard_a_key();
    std::thread::sleep(Duration::from_millis(PAUSE + 20));
}

/// Turns of the loop until the editor changes, for at most five seconds.
fn until_answered(ghosts: &mut Ghosts, editor: &mut Editor, config: &Config) -> bool {
    until_answered_within(ghosts, editor, config, 5000)
}

/// [`until_answered`], for at most `ms`.
fn until_answered_within(
    ghosts: &mut Ghosts,
    editor: &mut Editor,
    config: &Config,
    ms: u64,
) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if ghosts.turn(editor, config, false, false) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn a_pause_asks_the_model_and_tab_takes_its_guess() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(
        r#"{"content":"，街上的燈一盞盞亮了。後來","stop":true}"#,
        Duration::ZERO,
        false,
    );
    let config = config_for(&server.endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ghosts = Ghosts::default();
    ghosts.heard_a_key();
    let due = ghosts
        .due_in(&editor, &config)
        .expect("a pause is waited for");
    assert!(due <= Duration::from_millis(PAUSE));
    assert!(
        !ghosts.turn(&mut editor, &config, false, false),
        "not before the pause"
    );
    std::thread::sleep(Duration::from_millis(PAUSE + 20));
    ghosts.turn(&mut editor, &config, false, false);
    assert_eq!(ghosts.due_in(&editor, &config), None, "asked once");
    let body = server
        .bodies
        .recv_timeout(Duration::from_secs(5))
        .expect("a request");
    let json: serde_json::Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(json["prompt"], "雨停了");
    assert_eq!(json["stream"], false);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(editor.ghost(), Some("，街上的燈一盞盞亮了。"));
    let shown = render(&editor, &config, 60, 8);
    assert!(
        squeezed(&row_text(&shown, 0)).contains("雨停了，街上的燈一盞盞亮了。"),
        "{:?}",
        row_text(&shown, 0)
    );
    editor.on_key(Key::Tab);
    assert_eq!(
        editor.current_buffer().text(),
        "雨停了，街上的燈一盞盞亮了。"
    );
    assert_eq!(editor.ghost(), None);
}

#[test]
fn nothing_is_asked_while_a_code_is_being_composed() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(r#"{"content":"。"}"#, Duration::ZERO, false);
    let config = config_for(&server.endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ime = ImeSession::from_table_text(Scheme::LINGMING, "b 吧\n");
    ime.input('b');
    assert!(ime.is_composing());
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, ime.is_composing(), false);
    assert!(
        server
            .bodies
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "no request under a half-typed code"
    );
    assert_eq!(editor.ghost(), None);
}

#[test]
fn a_key_during_the_request_drops_its_answer() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(
        r#"{"content":"，天也亮了。"}"#,
        Duration::from_millis(300),
        false,
    );
    let config = config_for(&server.endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    server
        .bodies
        .recv_timeout(Duration::from_secs(5))
        .expect("the request went");
    // A key that changes nothing in the text still means the writer moved on.
    ghosts.heard_a_key();
    std::thread::sleep(Duration::from_millis(500));
    assert!(!ghosts.turn(&mut editor, &config, false, false));
    assert_eq!(editor.ghost(), None, "the answer was dropped");
}

#[test]
fn a_key_bound_to_ghost_text_ask_asks_without_the_pause_or_the_switch() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(r#"{"content":"，天也晴了。"}"#, Duration::ZERO, true);
    let mut config = config_for(&server.endpoint, false);
    config.ghost_text.pause = 60_000;
    let bound = Config::from_toml("[keys.insert]\n\"C-l\" = \"ghost_text_ask\"\n");
    config.keys = bound.keys;
    let mut editor = writing("雨停了");
    crate::settings::lay_keys(&config, &mut editor);
    assert!(!editor.ghost_text_on());
    let mut ghosts = Ghosts::default();
    ghosts.heard_a_key();
    assert_eq!(
        ghosts.due_in(&editor, &config),
        None,
        "no pause is waited for"
    );
    editor.on_key(Key::Ctrl('l'));
    ghosts.turn(&mut editor, &config, false, false);
    let body = server
        .bodies
        .recv_timeout(Duration::from_secs(5))
        .expect("asked at once");
    assert!(body.contains("雨停了"), "{body}");
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(editor.ghost(), Some("，天也晴了。"));

    // The keys `--keys` presses are answered before the next frame.
    let mut editor = writing("風起了");
    crate::settings::lay_keys(&config, &mut editor);
    editor.on_key(Key::Ctrl('l'));
    answer_at_once(&mut editor, &config, false);
    assert!(server.bodies.recv_timeout(Duration::from_secs(5)).is_ok());
    assert_eq!(editor.ghost(), Some("，天也晴了。"));
}

#[test]
fn a_server_that_cannot_be_reached_is_said_once() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // A port that was free a moment ago, and is closed now.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let endpoint = format!("http://127.0.0.1:{port}");
    let config = config_for(&endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    editor.set_status(String::new());
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(
        editor.status(),
        say!("edit.ghost-text-unreachable", endpoint.as_str())
    );
    // The next pause fails as quietly as the writer would wish.
    editor.set_status(String::new());
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert!(!until_answered_within(
        &mut ghosts,
        &mut editor,
        &config,
        1500
    ));
    assert_eq!(editor.status(), "");
    // Turned off and on again, it is said again.
    editor.set_ghost_text_on(false);
    ghosts.turn(&mut editor, &config, false, false);
    editor.set_ghost_text_on(true);
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert!(!editor.status().is_empty());
}

#[test]
fn the_command_row_says_while_it_is_on() {
    let config = Config::default();
    let mut editor = writing("雨停了");
    let tag = say!("ui.ghost-text-tag");
    let row = |editor: &Editor| {
        let shown = render(editor, &config, 60, 8);
        squeezed(&row_text(&shown, 7))
    };
    assert!(!row(&editor).contains(&tag));
    editor.execute(":ghost-text").unwrap();
    assert!(editor.ghost_text_on());
    editor.set_status(String::new());
    assert!(row(&editor).contains(&tag), "{:?}", row(&editor));
}

/// A server that answers each connection with the next of `answers`, as
/// it is, and then closes.
fn fake_raw(answers: Vec<String>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for (stream, answer) in listener.incoming().zip(answers) {
            let Ok(mut stream) = stream else { break };
            read_request(&mut stream);
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A chunk size no answer could have is a failure said like any other, and
/// the next request is still answered.
#[test]
fn a_hostile_chunk_size_leaves_the_worker_working() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let hostile = format!(
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\nabc\r\n0\r\n\r\n",
        usize::MAX - 1
    );
    let body = r#"{"content":"，路也乾了。"}"#;
    let fine = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let endpoint = fake_raw(vec![hostile, fine]);
    let config = config_for(&endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    editor.set_status(String::new());
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(editor.ghost(), None);
    assert!(!editor.status().is_empty(), "the failure is said");
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(editor.ghost(), Some("，路也乾了。"));
}

/// While terminal events wait to be read the answer stays unoffered, so a
/// key pressed before it was drawn cannot take it.
#[test]
fn an_answer_waits_while_events_are_queued() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(r#"{"content":"，風也停了。"}"#, Duration::ZERO, false);
    let config = config_for(&server.endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    server
        .bodies
        .recv_timeout(Duration::from_secs(5))
        .expect("the request went");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!ghosts.turn(&mut editor, &config, false, true));
    assert_eq!(editor.ghost(), None, "not while a key waits");
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(editor.ghost(), Some("，風也停了。"), "kept for after");
}

/// A click, a drag or the wheel puts away the request in flight, as a key
/// does; the pointer passing over the page does not.
#[test]
fn the_mouse_counts_as_a_key() {
    use ratatui::crossterm::event::{MouseButton, MouseEventKind};
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for (kind, drops) in [
        (MouseEventKind::Down(MouseButton::Left), true),
        (MouseEventKind::Drag(MouseButton::Left), true),
        (MouseEventKind::ScrollDown, true),
        (MouseEventKind::Moved, false),
    ] {
        let server = fake(
            r#"{"content":"，天也亮了。"}"#,
            Duration::from_millis(200),
            false,
        );
        let config = config_for(&server.endpoint, true);
        let mut editor = writing("雨停了");
        editor.set_ghost_text_on(true);
        let mut ghosts = Ghosts::default();
        pause(&mut ghosts);
        ghosts.turn(&mut editor, &config, false, false);
        server
            .bodies
            .recv_timeout(Duration::from_secs(5))
            .expect("the request went");
        ghosts.heard_the_mouse(kind);
        assert_eq!(
            ghosts.due_in(&editor, &config).is_some(),
            drops,
            "{kind:?} starts the pause again"
        );
        // No second pause asks again: only the first answer can come.
        editor.set_ghost_text_on(false);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(
            ghosts.turn(&mut editor, &config, false, false),
            !drops,
            "{kind:?}"
        );
    }
}

/// The settings panel unticking it goes through the same reload, and puts a
/// guess away as `:ghost-text off` does.
#[test]
fn the_setting_turned_off_puts_a_guess_away() {
    let mut editor = writing("雨停了");
    let mut config = Config::default();
    config.ghost_text.on = true;
    crate::settings::apply_to_editor(&config, &mut editor, None);
    editor.set_ghost("，天也晴了。");
    config.ghost_text.on = false;
    crate::settings::apply_to_editor(&config, &mut editor, None);
    assert!(!editor.ghost_text_on());
    assert_eq!(editor.ghost(), None);
}

/// The request a pause sent: its first line and its JSON.
fn the_request(server: &Fake) -> (String, serde_json::Value) {
    let body = server
        .bodies
        .recv_timeout(Duration::from_secs(5))
        .expect("a request");
    let line = server
        .lines
        .recv_timeout(Duration::from_secs(5))
        .expect("its first line");
    (line, serde_json::from_str(&body).expect("JSON"))
}

/// Ollama is asked at `/api/generate` for the model named, raw, and its
/// `response` is the guess.
#[test]
fn ollama_is_asked_by_model_and_its_response_drawn() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(
        r#"{"model":"base","response":"，路面還濕着。後來","done":true}"#,
        Duration::ZERO,
        false,
    );
    let mut config = config_for(&server.endpoint, true);
    config.ghost_text.server = yumete_config::GhostServer::Ollama;
    config.ghost_text.model = "base".to_string();
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    let (line, json) = the_request(&server);
    assert_eq!(
        line, "post /api/generate http/1.1",
        "the head is read lowered"
    );
    assert_eq!(json["model"], "base");
    assert_eq!(json["prompt"], "雨停了");
    assert_eq!(json["raw"], true);
    assert_eq!(json["stream"], false);
    assert!(json.get("suffix").is_none(), "{json}");
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(editor.ghost(), Some("，路面還濕着。"));
}

/// Ollama with no model named is said once, and nothing is sent.
#[test]
fn ollama_without_a_model_is_said_once_and_not_asked() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(r#"{"response":"。"}"#, Duration::ZERO, false);
    let mut config = config_for(&server.endpoint, true);
    config.ghost_text.server = yumete_config::GhostServer::Ollama;
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    editor.set_status(String::new());
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    assert!(ghosts.turn(&mut editor, &config, false, false));
    assert_eq!(editor.status(), say!("edit.ghost-text-no-model"));
    editor.set_status(String::new());
    pause(&mut ghosts);
    assert!(!ghosts.turn(&mut editor, &config, false, false));
    assert_eq!(editor.status(), "", "said once");
    assert!(
        server
            .bodies
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "nothing sent"
    );
}

/// A server's own error is said in its words.
#[test]
fn a_servers_own_error_is_said() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let body = r#"{"error":"model 'base' not found"}"#;
    let answer = format!(
        "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let endpoint = fake_raw(vec![answer]);
    let mut config = config_for(&endpoint, true);
    config.ghost_text.server = yumete_config::GhostServer::Ollama;
    config.ghost_text.model = "base".to_string();
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(
        editor.status(),
        say!(
            "edit.ghost-text-refused",
            endpoint.as_str(),
            "model 'base' not found"
        )
    );
}

/// An answer is kept: back at the same text, after leaving it or undoing to
/// it, the guess comes at once and nothing is sent. Another model forgets
/// what was kept.
#[test]
fn a_kept_answer_is_given_again_without_asking() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let server = fake(r#"{"content":"，天也亮了。"}"#, Duration::ZERO, false);
    let mut config = config_for(&server.endpoint, true);
    let mut editor = writing("雨停了");
    editor.set_ghost_text_on(true);
    let mut ghosts = Ghosts::default();
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    the_request(&server);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(ghosts.kept(), 1);

    // Out of Insert and back to the same spot.
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('A'));
    assert_eq!(editor.ghost(), None);
    pause(&mut ghosts);
    assert!(ghosts.turn(&mut editor, &config, false, false), "at once");
    assert_eq!(editor.ghost(), Some("，天也亮了。"));

    // Typed over and taken back: another revision, the same text.
    editor.on_key(Key::Char('x'));
    assert_eq!(editor.ghost(), None);
    editor.on_key(Key::Backspace);
    assert_eq!(editor.current_buffer().text(), "雨停了");
    pause(&mut ghosts);
    assert!(ghosts.turn(&mut editor, &config, false, false), "at once");
    assert_eq!(editor.ghost(), Some("，天也亮了。"));
    assert!(
        server
            .bodies
            .recv_timeout(Duration::from_millis(300))
            .is_err(),
        "nothing sent for either"
    );

    // Another model: what was kept is forgotten, and the pause asks.
    config.ghost_text.model = "another".to_string();
    editor.on_key(Key::Esc);
    editor.on_key(Key::Char('A'));
    pause(&mut ghosts);
    ghosts.turn(&mut editor, &config, false, false);
    assert_eq!(ghosts.kept(), 0);
    the_request(&server);
    assert!(until_answered(&mut ghosts, &mut editor, &config));
    assert_eq!(ghosts.kept(), 1);
}

/// With `infill` the text after the caret goes too: to `/infill` for
/// `llama-server`, as the suffix of a request that is not raw for Ollama.
#[test]
fn infill_sends_the_text_after_the_caret() {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    for server_kind in [
        yumete_config::GhostServer::Llama,
        yumete_config::GhostServer::Ollama,
    ] {
        let server = fake(
            r#"{"content":"，風也停了。","response":"，風也停了。"}"#,
            Duration::ZERO,
            false,
        );
        let mut config = config_for(&server.endpoint, true);
        config.ghost_text.server = server_kind;
        config.ghost_text.model = "fim".to_string();
        config.ghost_text.infill = true;
        let mut editor = writing("雨停了\n\n後來天晴了。");
        editor.on_key(Key::Esc);
        editor.on_key(Key::Char('g'));
        editor.on_key(Key::Char('g'));
        editor.on_key(Key::Char('A'));
        assert_eq!(editor.cursor_line(), 0);
        editor.set_ghost_text_on(true);
        let mut ghosts = Ghosts::default();
        pause(&mut ghosts);
        ghosts.turn(&mut editor, &config, false, false);
        let (line, json) = the_request(&server);
        match server_kind {
            yumete_config::GhostServer::Llama => {
                assert_eq!(line, "post /infill http/1.1");
                assert_eq!(json["input_prefix"], "雨停了");
                assert_eq!(json["input_suffix"], "\n\n後來天晴了。");
            }
            yumete_config::GhostServer::Ollama => {
                assert_eq!(line, "post /api/generate http/1.1");
                assert_eq!(json["prompt"], "雨停了");
                assert_eq!(json["suffix"], "\n\n後來天晴了。");
                assert!(json.get("raw").is_none(), "{json}");
            }
        }
        assert!(until_answered(&mut ghosts, &mut editor, &config));
        assert_eq!(editor.ghost(), Some("，風也停了。"));
    }
}
