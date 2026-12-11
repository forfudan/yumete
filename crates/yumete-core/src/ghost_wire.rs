//! **The talk with the model behind ghost text**, as bytes: the request
//! llama.cpp's `llama-server` answers at `POST /completion`, and the reading
//! of its answer. No socket here: the front end owns the connection
//! (`yumete-tui`'s `ghost_text.rs`), so all of this is tested on strings.
//!
//! Plain HTTP/1.1 to `http://host:port[/base]` and nothing more: the model is
//! meant to run on the writer's own machine, and a library for TLS, proxies
//! and redirects would be most of this editor's dependencies for a request
//! that goes to `127.0.0.1`. The answer may come with a `Content-Length`,
//! chunked, or as everything until the server closes; all three are read.

/// How many tokens the model may write: a sentence's worth, which is all a
/// guess is cut to ([`crate::editor::ghost::cut_ghost`]).
pub const PREDICT: usize = 48;

/// How long the model may spend writing, in milliseconds — the server's own
/// limit, so a slow machine gives a shorter guess rather than a late one.
pub const MODEL_MS: u64 = 1000;

/// **Where the model listens**, read from `[ghost_text] endpoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// The host as written, brackets and all for IPv6 (`[::1]`).
    pub host: String,
    pub port: u16,
    /// The path the server's own paths hang from: empty, or `/llm`.
    pub base: String,
}

impl Endpoint {
    /// `http://host[:port][/base]`; `None` for any other scheme, a missing
    /// host or a port that is not one.
    pub fn parse(url: &str) -> Option<Endpoint> {
        let rest = url.trim().strip_prefix("http://")?;
        let (authority, base) = match rest.find('/') {
            Some(at) => (&rest[..at], rest[at..].trim_end_matches('/')),
            None => (rest, ""),
        };
        // The port is after the last colon that is not inside `[…]`.
        let bracket = authority.rfind(']').unwrap_or(0);
        let (host, port) = match authority[bracket..].rfind(':') {
            Some(at) => {
                let at = bracket + at;
                (&authority[..at], authority[at + 1..].parse().ok()?)
            }
            None => (authority, 80),
        };
        if host.is_empty() || host.contains(['@', ' ']) {
            return None;
        }
        Some(Endpoint {
            host: host.to_string(),
            port,
            base: base.to_string(),
        })
    }

    /// `host:port`, to connect to and to name in `Host:`.
    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

/// The JSON `/completion` is sent: the prompt, a sentence's worth of tokens,
/// one line, the server's prompt cache, and no streaming.
pub fn body(prompt: &str) -> String {
    serde_json::json!({
        "prompt": prompt,
        "n_predict": PREDICT,
        "cache_prompt": true,
        "stop": ["\n"],
        "t_max_predict_ms": MODEL_MS,
        "stream": false,
    })
    .to_string()
}

/// **The whole request**, head and body. `Connection: close`, so the answer
/// ends where the connection does even from a server that sends no length.
pub fn request(endpoint: &Endpoint, prompt: &str) -> Vec<u8> {
    let body = body(prompt);
    let mut out = format!(
        "POST {}/completion HTTP/1.1\r\n\
         Host: {}\r\n\
         Content-Type: application/json\r\n\
         Accept: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n",
        endpoint.base,
        endpoint.address(),
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// The head and the bytes after it, once the blank line has come.
fn split_head(bytes: &[u8]) -> Option<(String, &[u8])> {
    let at = bytes.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&bytes[..at]).into_owned();
    Some((head, &bytes[at + 4..]))
}

/// A header's value, its name in any case.
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then_some(value.trim())
    })
}

/// How the body is measured.
enum Framing {
    Length(usize),
    Chunked,
    /// Until the server closes.
    Close,
}

fn framing(head: &str) -> Framing {
    if header(head, "transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        return Framing::Chunked;
    }
    match header(head, "content-length").and_then(|v| v.parse().ok()) {
        Some(n) => Framing::Length(n),
        None => Framing::Close,
    }
}

/// **A chunked body put back together**: `Ok(None)` while its last chunk
/// has not come, `Err` when it is not chunked as HTTP says — a size that is
/// not one, or chunk data not followed by its line end. Extensions after a
/// size and the trailers after the last chunk are passed over. A size no
/// answer could have is an error, never arithmetic that overflows.
pub fn dechunk(mut body: &[u8]) -> Result<Option<Vec<u8>>, &'static str> {
    const BROKEN: &str = "the answer is not chunked as it says";
    let mut out = Vec::new();
    loop {
        let Some(end) = body.windows(2).position(|w| w == b"\r\n") else {
            return Ok(None);
        };
        let line = std::str::from_utf8(&body[..end]).map_err(|_| BROKEN)?;
        let size = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size, 16).map_err(|_| BROKEN)?;
        body = &body[end + 2..];
        if size == 0 {
            return Ok(Some(out));
        }
        let Some(data) = body.get(..size) else {
            return Ok(None);
        };
        let rest = &body[size..];
        let crlf = &rest[..rest.len().min(2)];
        if !b"\r\n".starts_with(crlf) {
            return Err(BROKEN);
        }
        if crlf.len() < 2 {
            return Ok(None);
        }
        out.extend_from_slice(data);
        body = &rest[2..];
    }
}

/// **Whether the answer has all come**, so the reading can stop before the
/// server closes. An answer measured by nothing is only whole when it does.
pub fn complete(bytes: &[u8]) -> bool {
    let Some((head, body)) = split_head(bytes) else {
        return false;
    };
    match framing(&head) {
        Framing::Length(n) => body.len() >= n,
        // A broken answer is as whole as it will get: reading on would only
        // wait for the timeout.
        Framing::Chunked => !matches!(dechunk(body), Ok(None)),
        Framing::Close => false,
    }
}

/// **The model's words, out of everything the server sent**: the `content`
/// of a JSON answer with a 2xx status. Why not, otherwise, in a few words.
pub fn answer(bytes: &[u8]) -> Result<String, String> {
    let (head, body) = split_head(bytes).ok_or("no HTTP answer")?;
    let status = head
        .lines()
        .next()
        .filter(|line| line.starts_with("HTTP/"))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("no HTTP answer")?;
    let body = match framing(&head) {
        Framing::Length(n) if body.len() >= n => body[..n].to_vec(),
        Framing::Length(_) => return Err("the answer was cut short".to_string()),
        Framing::Chunked => dechunk(body)?.ok_or("the answer was cut short")?,
        Framing::Close => body.to_vec(),
    };
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    let json: serde_json::Value =
        serde_json::from_slice(&body).map_err(|_| "the answer is not JSON".to_string())?;
    json.get("content")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "the answer has no content".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local() -> Endpoint {
        Endpoint::parse("http://127.0.0.1:8080").unwrap()
    }

    #[test]
    fn an_endpoint_is_plain_http_with_a_host() {
        assert_eq!(
            local(),
            Endpoint {
                host: "127.0.0.1".into(),
                port: 8080,
                base: String::new()
            }
        );
        let with_base = Endpoint::parse(" http://models.lan/llm/ ").unwrap();
        assert_eq!(
            (with_base.address(), with_base.base.as_str()),
            ("models.lan:80".to_string(), "/llm")
        );
        let six = Endpoint::parse("http://[::1]:9000").unwrap();
        assert_eq!(six.address(), "[::1]:9000");
        for wrong in [
            "https://127.0.0.1:8080",
            "127.0.0.1:8080",
            "http://",
            "http://:8080",
            "http://host:port",
            "http://host:70000",
        ] {
            assert_eq!(Endpoint::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_request_posts_the_prompt_to_completion() {
        let bytes = request(&local(), "The rain had stopped, and");
        let text = String::from_utf8(bytes).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        assert_eq!(lines.next(), Some("POST /completion HTTP/1.1"));
        assert!(head.contains("\r\nHost: 127.0.0.1:8080\r\n"));
        assert!(head.contains("\r\nContent-Type: application/json\r\n"));
        assert!(head.contains("\r\nConnection: close"));
        assert!(head.contains(&format!("\r\nContent-Length: {}", body.len())));
        let json: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(json["prompt"], "The rain had stopped, and");
        assert_eq!(json["n_predict"], 48);
        assert_eq!(json["cache_prompt"], true);
        assert_eq!(json["stop"], serde_json::json!(["\n"]));
        assert_eq!(json["t_max_predict_ms"], 1000);
        assert_eq!(json["stream"], false);
    }

    #[test]
    fn the_base_path_goes_before_completion() {
        let endpoint = Endpoint::parse("http://localhost:8081/v1").unwrap();
        let text = String::from_utf8(request(&endpoint, "x")).unwrap();
        assert!(text.starts_with("POST /v1/completion HTTP/1.1\r\nHost: localhost:8081\r\n"));
    }

    #[test]
    fn a_prompt_in_any_script_is_counted_in_bytes() {
        let text = String::from_utf8(request(&local(), "雨停了，")).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        assert!(head.contains(&format!("Content-Length: {}", body.len())));
        assert!(body.len() > body.chars().count());
    }

    #[test]
    fn an_answer_with_a_length() {
        let body = r#"{"content":" the streets shone.","stop":true}"#;
        let raw = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        assert!(complete(raw.as_bytes()));
        assert_eq!(answer(raw.as_bytes()).unwrap(), " the streets shone.");
        // Less than the length says is not whole yet.
        let short = &raw.as_bytes()[..raw.len() - 3];
        assert!(!complete(short));
        assert!(answer(short).is_err());
    }

    #[test]
    fn a_chunked_answer() {
        let raw = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                   7\r\n{\"conte\r\n\
                   a;ext=1\r\nnt\":\"ok.\"}\r\n\
                   0\r\nX-Trailer: 1\r\n\r\n";
        assert!(complete(raw.as_bytes()));
        assert_eq!(answer(raw.as_bytes()).unwrap(), "ok.");
        assert!(!complete(&raw.as_bytes()[..raw.len() - 20]));
    }

    #[test]
    fn chunks_put_back_together() {
        assert_eq!(
            dechunk(b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n").unwrap(),
            Some(b"abcde".to_vec())
        );
        assert_eq!(
            dechunk(b"A\r\n0123456789\r\n0\r\n\r\n").unwrap(),
            Some(b"0123456789".to_vec())
        );
        assert_eq!(dechunk(b"3\r\nabc\r\n"), Ok(None), "no last chunk yet");
        assert_eq!(dechunk(b"3\r\nab"), Ok(None), "a chunk not all here");
        assert_eq!(
            dechunk(b"3\r\nabc\r"),
            Ok(None),
            "its line end not all here"
        );
        assert!(dechunk(b"zz\r\nabc\r\n0\r\n\r\n").is_err(), "not a size");
    }

    /// A server that lies about a chunk's size gets an error back, not a
    /// panic in the thread that reads it.
    #[test]
    fn a_hostile_chunk_size_is_an_error() {
        let huge = format!("{:x}\r\nabc\r\n0\r\n\r\n", usize::MAX);
        assert_eq!(dechunk(huge.as_bytes()), Ok(None), "more than came");
        let huge = format!("{:x}\r\nabc", usize::MAX - 1);
        assert_eq!(dechunk(huge.as_bytes()), Ok(None));
        let over = "1ffffffffffffffffffff\r\nabc\r\n0\r\n\r\n";
        assert!(dechunk(over.as_bytes()).is_err(), "no size at all");
        assert!(
            dechunk(b"3\r\nabcde\r\n0\r\n\r\n").is_err(),
            "more data than the size"
        );
        let raw = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                   3\r\n{\"cXX\r\n0\r\n\r\n";
        assert!(complete(raw.as_bytes()), "nothing to wait for");
        assert!(answer(raw.as_bytes()).is_err());
        let raw = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{{}}",
            usize::MAX
        );
        assert!(!complete(raw.as_bytes()));
        assert!(answer(raw.as_bytes()).is_err());
    }

    #[test]
    fn an_answer_until_the_server_closes() {
        let raw = "HTTP/1.0 200 OK\r\n\r\n{\"content\":\"and then\"}";
        assert!(!complete(raw.as_bytes()), "only the close says it is whole");
        assert_eq!(answer(raw.as_bytes()).unwrap(), "and then");
    }

    #[test]
    fn a_bad_answer_says_why() {
        let refused = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(answer(refused.as_bytes()).unwrap_err(), "HTTP 503");
        let not_json = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
        assert!(answer(not_json.as_bytes()).is_err());
        let no_content = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert!(answer(no_content.as_bytes()).is_err());
        assert!(answer(b"SSH-2.0-OpenSSH\r\n\r\n").is_err());
        assert!(answer(b"").is_err());
    }
}
