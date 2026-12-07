//! **Talking to a language server — the wire, not the process** (#53/#54,
//! L2).
//!
//! [`crate::problem`] holds what a server *said*; this holds **how it is
//! said**. Everything in this module is a pure function over bytes and
//! strings: frame a message, take a message off a buffer, build the four
//! requests that matter, read a notification. Nothing here spawns anything,
//! opens anything, or blocks — the process and the thread belong to the front
//! end, which already owns the event loop.
//!
//! **That split is what makes this testable at all.** A protocol bug found
//! against a live `rust-analyzer` costs a spawn, a handshake and a guess about
//! whose fault it was; found here it costs a string literal.
//!
//! ## Why there is no `tower-lsp`, and no async
//!
//! 三條規矩，寫在 `development.md` §5.4：**不要 async、不要
//! tokio、不要 `tower-lsp`**，新依賴只有 `serde_json`。The editor's event loop
//! is a `mpsc::Receiver` with a timeout, and it has carried every background
//! job this program has (the typesetter, git, the IME) without one. An async
//! runtime here would be a second way for things to happen, which is the
//! expensive kind of dependency.
//!
//! ## The one trap
//!
//! Warning: **LSP counts characters in UTF-16 code units.** Not bytes, not
//! characters — the unit of a language nobody here writes in. For ASCII the
//! three agree, which is exactly why it goes unnoticed until a Chinese comment
//! or a `𝄞` puts every mark on a line in the wrong place. So nothing in this
//! module quietly calls a UTF-16 number a column: [`crate::problem::Problem`]
//! carries `utf16_column` under that name, and turning it into a character
//! offset is [`crate::problem::char_column`], which needs the line's text and
//! is therefore done where the text is.

use crate::problem::{Problem, Severity};
use std::path::{Path, PathBuf};

/// Wrap a JSON body in the header a language server reads.
///
/// Warning: **The length is in bytes, not characters** — a message carrying a
/// Chinese identifier is longer than it looks, and a server given the
/// character count waits forever for the rest of a message that already
/// arrived.
pub fn frame(body: &str) -> Vec<u8> {
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

/// Take one complete message off the front of `buf`, if one is there.
///
/// `None` means 「not yet」, never 「broken」: a socket hands over whatever has
/// arrived, and half a message is the normal state of affairs. The caller reads
/// more and asks again.
///
/// Warning: **Other headers are allowed and must be skipped.** `Content-Type` is in
/// the specification, and a reader that insisted the first header was the
/// length would desynchronise on the first server that sends one — after which
/// every later message is garbage, and the symptom is 「diagnostics stopped
/// halfway through」.
pub fn take_frame(buf: &mut Vec<u8>) -> Option<String> {
    let end = find(buf, b"\r\n\r\n")?;
    let head = std::str::from_utf8(&buf[..end]).ok()?;
    let length: usize = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().ok())?
        })
        // A header block with no length is not a message this can ever
        // recover from; dropping it is the only way to get back in step.
        .unwrap_or(0);
    let from = end + 4;
    if buf.len() < from + length {
        return None;
    }
    let body = String::from_utf8(buf[from..from + length].to_vec()).ok();
    buf.drain(..from + length);
    body
}

/// Where `needle` starts in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---- What we say ----------------------------------------------------------

/// The `initialize` request — the first thing any server is sent.
///
/// **What is claimed here is what the server will send.** The capabilities are
/// deliberately thin: this step wants `publishDiagnostics` and nothing else,
/// and a server told we can render markdown hovers will spend work making
/// them.
///
/// Warning: **`completionItem.snippetSupport` is claimed `false` on purpose**
/// (#53 ④). A snippet is not text — it is `counted(${1:text})`, a form with
/// holes in it, and an editor that does not fill the holes has to put those
/// six characters into the reader's file. Saying so is what makes
/// `rust-analyzer` send `counted` instead, which is exactly what this step can
/// insert. Warning: **Claiming it and then not expanding is the bug**, and it is a
/// quiet one: it only shows up on functions.
///
/// Warning: **`synchronization.didSave` is not a nicety.** A server that runs a real
/// compiler (rust-analyzer's `cargo check`) only re-runs it when the file is
/// saved, and a client that never claims to send saves is never sent one.
/// Without this line, an error stays on the screen after the line that caused
/// it is deleted.
/// Warning: **`contentFormat` 是一張按偏好排的單子，頭一個就是要的那一個。**
/// 寫成 `["plaintext","markdown"]`，pylsp 就照單取頭一個，回 `kind: "plaintext"`
/// 的生 docstring——Python 的 docstring 慣例是 reStructuredText，`Main API`
/// 底下那一行 `======` 會原樣畫出來。排 `markdown` 在前，pylsp 就走 `docstring-to-markdown`
/// 把 reST/numpydoc 譯成 Markdown 再送（譯不動的原樣退回，不會更差）。
///
/// `options` is the server's `config` (`[lsp.<language>] config = {...}`),
/// sent as `initializationOptions` the way helix sends it; with
/// none the key is left out. `workspace.configuration` is claimed because
/// the same table now answers `workspace/configuration` ([`read_with`]).
pub fn initialize(id: i64, root: &Path, options: Option<&serde_json::Value>) -> String {
    let root = uri_of(root);
    let options = options
        .map(|o| format!(r#","initializationOptions":{o}"#))
        .unwrap_or_default();
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"initialize","params":{{"processId":{pid},"rootUri":{root}{options},"capabilities":{{"window":{{"workDoneProgress":true}},"workspace":{{"applyEdit":true,"workspaceEdit":{{"documentChanges":true}},"symbol":{{}},"configuration":true,"didChangeConfiguration":{{"dynamicRegistration":false}}}},"textDocument":{{"publishDiagnostics":{{"relatedInformation":false}},"synchronization":{{"didSave":true}},"references":{{}},"documentHighlight":{{}},"rangeFormatting":{{}},"documentSymbol":{{"hierarchicalDocumentSymbolSupport":true}},"rename":{{"prepareSupport":false}},"codeAction":{{"codeActionLiteralSupport":{{"codeActionKind":{{"valueSet":["","quickfix","refactor","refactor.extract","refactor.inline","refactor.rewrite","source","source.organizeImports"]}}}}}},"hover":{{"contentFormat":["markdown","plaintext"]}},"completion":{{"completionItem":{{"snippetSupport":false}}}},"signatureHelp":{{"signatureInformation":{{"documentationFormat":["markdown","plaintext"],"parameterInformation":{{"labelOffsetSupport":true}},"activeParameterSupport":true}}}}}}}}}}}}"#,
        pid = std::process::id(),
        root = json_string(&root),
    )
}

/// The `initialized` notification — 「go ahead」, sent once the answer to
/// [`initialize`] is in. Warning: A server that never gets it may never start work.
pub fn initialized() -> String {
    r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.to_string()
}

/// `workspace/didChangeConfiguration` with the server's whole `config`, sent
/// right after [`initialized`] when it has one. helix does this (and says
/// Neovim does too): some servers read their settings only from this push.
pub fn did_change_configuration(settings: &serde_json::Value) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"workspace/didChangeConfiguration","params":{{"settings":{settings}}}}}"#
    )
}

/// `textDocument/didOpen` — this file, this language, this text.
pub fn did_open(path: &Path, language: &str, version: i64, text: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":{uri},"languageId":{language},"version":{version},"text":{text}}}}}}}"#,
        uri = json_string(&uri_of(path)),
        language = json_string(language),
        text = json_string(text),
    )
}

/// `textDocument/didChange`, **whole file** (`TextDocumentSyncKind.Full`).
///
/// Warning: **The whole file, on purpose.** Incremental sync is a second model of
/// what the document is, kept in step with this one by hand — and when it
/// drifts the server answers about text nobody has, which looks exactly like a
/// server bug. A megabyte of Rust is a millisecond of JSON; the moment that
/// stops being true is the moment to write the incremental path, and not
/// before.
pub fn did_change(path: &Path, version: i64, text: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":{uri},"version":{version}}},"contentChanges":[{{"text":{text}}}]}}}}"#,
        uri = json_string(&uri_of(path)),
        text = json_string(text),
    )
}

/// `textDocument/definition` — 「where is this thing written?」 (#53 ②).
///
/// Warning: **The column is in UTF-16 code units**, like every position on this
/// wire. [`crate::problem::utf16_column`] turns a character offset into one,
/// and it needs the line's text to do it.
pub fn definition(id: i64, path: &Path, line: usize, utf16_column: usize) -> String {
    goto(id, Goto::Definition, path, line, utf16_column)
}

/// **Which place a `g` key asks for** (helix's `gd` `gD` `gy`
/// `gi`): four requests with one shape, question and answer alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Goto {
    #[default]
    Definition,
    Declaration,
    TypeDefinition,
    Implementation,
}

impl Goto {
    pub fn method(self) -> &'static str {
        match self {
            Goto::Definition => "textDocument/definition",
            Goto::Declaration => "textDocument/declaration",
            Goto::TypeDefinition => "textDocument/typeDefinition",
            Goto::Implementation => "textDocument/implementation",
        }
    }
}

/// One of the four `g` questions, at a position.
pub fn goto(id: i64, kind: Goto, path: &Path, line: usize, utf16_column: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}}}}}}"#,
        method = kind.method(),
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/documentHighlight` — where the symbol at the caret stands
/// in this file (helix's `Space h`, `select_references_to_symbol_under_cursor`).
pub fn document_highlight(id: i64, path: &Path, line: usize, utf16_column: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/documentHighlight","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/rangeFormatting` — helix's `=` (`format_selections`):
/// the server's edits for the span, as the file indents.
pub fn range_formatting(
    id: i64,
    path: &Path,
    from: (usize, usize),
    to: (usize, usize),
    tab_size: usize,
    insert_spaces: bool,
) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/rangeFormatting","params":{{"textDocument":{{"uri":{uri}}},"range":{{"start":{{"line":{},"character":{}}},"end":{{"line":{},"character":{}}}}},"options":{{"tabSize":{tab_size},"insertSpaces":{insert_spaces}}}}}}}"#,
        from.0,
        from.1,
        to.0,
        to.1,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/references` — 「where else is this used?」 (`gr`),
/// the declaration included, as helix asks it.
pub fn references(id: i64, path: &Path, line: usize, utf16_column: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/references","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}},"context":{{"includeDeclaration":true}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/documentSymbol` — what this file defines (`空格 s`,
/// helix's symbol picker).
pub fn document_symbol(id: i64, path: &Path) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/documentSymbol","params":{{"textDocument":{{"uri":{uri}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `workspace/symbol` — what the project defines that matches `query`
/// (`空格 S`), asked again as the query changes, as helix does.
pub fn workspace_symbol(id: i64, query: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"workspace/symbol","params":{{"query":{query}}}}}"#,
        query = json_string(query),
    )
}

/// One symbol a server named: what it is called, what kind of thing it is
/// (LSP's names, as helix shows them), what it sits in, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    pub container: Option<String>,
    /// `None` for a document's own symbols: they are in the file asked about.
    pub path: Option<PathBuf>,
    pub line: usize,
    /// Warning: In **UTF-16 code units**, as it arrived.
    pub utf16_column: usize,
}

/// LSP's `SymbolKind`, by number, as helix spells it.
fn symbol_kind(n: i64) -> &'static str {
    const NAMES: [&str; 26] = [
        "file",
        "module",
        "namespace",
        "package",
        "class",
        "method",
        "property",
        "field",
        "constructor",
        "enum",
        "interface",
        "function",
        "variable",
        "constant",
        "string",
        "number",
        "boolean",
        "array",
        "object",
        "key",
        "null",
        "enum_member",
        "struct",
        "event",
        "operator",
        "type_param",
    ];
    usize::try_from(n - 1)
        .ok()
        .and_then(|i| NAMES.get(i))
        .copied()
        .unwrap_or("symbol")
}

/// A `documentSymbol` or `workspace/symbol` answer, flattened: a
/// `DocumentSymbol` tree (each child's container is its parent's name), or
/// `SymbolInformation` / `WorkspaceSymbol` entries, which say their own.
fn symbols(result: Option<&serde_json::Value>) -> Vec<Symbol> {
    fn walk(value: &serde_json::Value, container: Option<&str>, out: &mut Vec<Symbol>) {
        let Some(name) = value.get("name").and_then(|n| n.as_str()) else {
            return;
        };
        let kind = symbol_kind(value.get("kind").and_then(|k| k.as_i64()).unwrap_or(0));
        let at = |range: Option<&serde_json::Value>| -> (usize, usize) {
            let start = range.and_then(|r| r.get("start"));
            let n = |key: &str| {
                start
                    .and_then(|s| s.get(key))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as usize
            };
            (n("line"), n("character"))
        };
        match value.get("location") {
            // SymbolInformation / WorkspaceSymbol.
            Some(location) => {
                let path = location
                    .get("uri")
                    .and_then(|u| u.as_str())
                    .and_then(path_of);
                let (line, utf16_column) = at(location.get("range"));
                out.push(Symbol {
                    name: name.to_string(),
                    kind,
                    container: value
                        .get("containerName")
                        .and_then(|c| c.as_str())
                        .filter(|c| !c.is_empty())
                        .map(str::to_string),
                    path,
                    line,
                    utf16_column,
                });
            }
            // DocumentSymbol, with its children.
            None => {
                let (line, utf16_column) =
                    at(value.get("selectionRange").or_else(|| value.get("range")));
                out.push(Symbol {
                    name: name.to_string(),
                    kind,
                    container: container.map(str::to_string),
                    path: None,
                    line,
                    utf16_column,
                });
                for child in value
                    .get("children")
                    .and_then(|c| c.as_array())
                    .into_iter()
                    .flatten()
                {
                    walk(child, Some(name), out);
                }
            }
        }
    }
    let mut out = Vec::new();
    for value in result.and_then(|r| r.as_array()).into_iter().flatten() {
        walk(value, None, &mut out);
    }
    out
}

/// `textDocument/rename` — the thing under the caret, called `new_name`
/// wherever it is used (`:lsp-rename`).
pub fn rename(id: i64, path: &Path, line: usize, utf16_column: usize, new_name: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/rename","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}},"newName":{name}}}}}"#,
        uri = json_string(&uri_of(path)),
        name = json_string(new_name),
    )
}

/// `textDocument/codeAction` — what can be done here (`空格 a`).
///
/// `from` and `to` are (line, UTF-16 column). `diagnostics` are the server's
/// own diagnostics over that range, as it sent them: a quick fix is found by
/// the complaint it fixes, so they go back word for word.
pub fn code_action(
    id: i64,
    path: &Path,
    from: (usize, usize),
    to: (usize, usize),
    diagnostics: &[String],
) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/codeAction","params":{{"textDocument":{{"uri":{uri}}},"range":{{"start":{{"line":{},"character":{}}},"end":{{"line":{},"character":{}}}}},"context":{{"diagnostics":[{}],"triggerKind":1}}}}}}"#,
        from.0,
        from.1,
        to.0,
        to.1,
        diagnostics.join(","),
        uri = json_string(&uri_of(path)),
    )
}

/// `workspace/executeCommand` — a code action that is a command rather than
/// an edit. The server usually answers by asking us to apply an edit
/// ([`Notice::ApplyEdit`]).
pub fn execute_command(id: i64, command: &str, arguments: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"workspace/executeCommand","params":{{"command":{command},"arguments":{arguments}}}}}"#,
        command = json_string(command),
    )
}

/// The answer to a server's `workspace/applyEdit`.
pub fn applied(id: &str, applied: bool) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"applied":{applied}}}}}"#)
}

/// One change to one file: replace a span with text. Lines from zero, columns
/// in **UTF-16 code units**, as the wire has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub path: PathBuf,
    pub from: (usize, usize),
    pub to: (usize, usize),
    pub text: String,
}

/// **One thing a server offers to do** (`textDocument/codeAction`): the title
/// to show, and an edit, or a command to run, or both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub title: String,
    pub edits: Vec<TextEdit>,
    /// The command's name and its arguments as raw JSON, to send back as
    /// [`execute_command`] has them.
    pub command: Option<(String, String)>,
    /// Which server offered it — a command goes back to the one that knows
    /// it. Filled in by the front end; empty as read.
    pub server: String,
}

/// `textDocument/hover` — 「這是什麽？」 (#53 ③).
///
/// The column is UTF-16, like every position on this wire.
pub fn hover(id: i64, path: &Path, line: usize, utf16_column: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/hover","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/signatureHelp` —— **這個括號裏該填什麼**。
///
/// 插入模式裏打 `(`，不必另按一鍵，函數的簽名與說明就浮出來。
///
/// Warning: **它和 hover 是兩個請求。** hover 答的是「光標底下這個名字是什麼」，這一支
/// 答的是「你正在填的這一次調用，簽名長什麼樣、填到第幾個參數了」——位置一樣，問題
/// 不一樣。helix 的 `auto-signature-help` 問的就是它。
///
/// `documentationFormat` 報 Markdown 在先：簽名底下畫得出說明（見
/// [`Signature::shown`]），說明裏的代碼塊照它的語法上色。
pub fn signature_help(id: i64, path: &Path, line: usize, utf16_column: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/signatureHelp","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/completion` — 「接下來能打什麽？」 (#53 ④).
pub fn completion(id: i64, path: &Path, line: usize, utf16_column: usize) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"textDocument/completion","params":{{"textDocument":{{"uri":{uri}}},"position":{{"line":{line},"character":{utf16_column}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/didSave` — 「這一份落盤了」。
///
/// Warning: **This is what re-runs the compiler.** rust-analyzer's own analysis
/// follows every `didChange`, but its `cargo check` — where 「cannot find
/// value ... in this scope」 comes from, the ones marked `(rustc)` — waits for
/// a save. No save, no new answer, and the old one stays on a line that is not
/// there any more.
///
/// The text is not sent: the server already has it from [`did_change`], and a
/// server that wants it back says so in `save.includeText`, which nothing here
/// claims.
pub fn did_save(path: &Path) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didSave","params":{{"textDocument":{{"uri":{uri}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `textDocument/didClose` — stop watching this one.
pub fn did_close(path: &Path) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didClose","params":{{"textDocument":{{"uri":{uri}}}}}}}"#,
        uri = json_string(&uri_of(path)),
    )
}

/// `shutdown`, then `exit` — the polite way out.
pub fn shutdown(id: i64) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"shutdown","params":null}}"#)
}

/// The notification that follows [`shutdown`].
pub fn exit() -> String {
    r#"{"jsonrpc":"2.0","method":"exit","params":null}"#.to_string()
}

// ---- What we hear ---------------------------------------------------------

/// One place a server pointed at — a file and a position in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    pub line: usize,
    /// Warning: In **UTF-16 code units**, as it arrived; see
    /// [`crate::problem::Problem::utf16_column`].
    pub utf16_column: usize,
}

/// What a message from the server turned out to be.
///
/// The answer is the large one, and every message is moved once, from the
/// reader thread through a channel: boxing it would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The answer to [`initialize`]: the handshake is done and
    /// [`initialized`] must go back before the server will work.
    ///
    /// `signature_triggers`: the characters it wants a `signatureHelp` asked
    /// on (`signatureHelpProvider.triggerCharacters`), empty when
    /// it named none.
    ///
    /// `name` and `version`: what its `serverInfo` says it is,
    /// `None` when it says nothing. The page window needs a tinymist new
    /// enough to hand a page over in memory, and an old one says nothing.
    Ready {
        signature_triggers: Vec<String>,
        name: Option<String>,
        version: Option<String>,
    },
    /// `textDocument/publishDiagnostics` — everything now true about one file.
    /// `raw` keeps each diagnostic as the server wrote it, with the lines it
    /// spans: a code action is asked with the ones it is about.
    Said {
        path: PathBuf,
        said: Vec<Problem>,
        raw: Vec<(usize, usize, String)>,
    },
    /// A request *from* the server that wants an answer (`window/workDoneProgress
    /// /create`, `client/registerCapability`). Warning: **An unanswered request can
    /// stall a server** — `rust-analyzer` waits on its own registration — so
    /// the id comes back out to be answered with an empty result.
    ///
    /// Warning: **號碼照 JSON 原樣帶着，不是 `i64`**。協議說 `id` 可以是數字
    /// **也可以是字串**；讀成 `as_i64()` 的話，字串號碼的請求就成了
    /// [`Notice::Nothing`]，**永遠没人答**，而那正是這一格存在的理由
    /// ——等自己註冊回音的服務器就停在那裏。`"3"` 原樣回 `"3"`，數字原樣回數字。
    Asked {
        id: String,
        /// What to answer: `null`, or for `workspace/configuration` one
        /// `null` per item asked about, which the spec wants as a list.
        result: String,
    },
    /// **The answer to something we asked**, with the id that says which.
    ///
    /// Warning: **Typed, not raw JSON.** Only the front end knows which id it sent
    /// for what, so the id comes back untouched — but the *shape* of the
    /// answer is this crate's business, and a `serde_json::Value` crossing the
    /// boundary would make it everybody's.
    /// Warning: **Both readings, because the reader cannot know which was asked.**
    /// An answer carries an id and no method — nothing else in it says whether
    /// it came back from `definition` or from `hover`. Only the front end knows
    /// what it sent that id for, so both readings are offered and it takes the
    /// one it is waiting for: a definition fills `places` and leaves `told`
    /// empty; a hover does the opposite; a server that answered `null` fills
    /// neither, which is 「nothing to say」 in both languages.
    Answer {
        id: i64,
        places: Vec<Place>,
        told: Option<Told>,
        offers: Vec<Offer>,
        /// `isIncomplete`: the server wants to be asked again as
        /// the word grows. A complete list is only narrowed here after that.
        incomplete: bool,
        /// 簽名那一問的答案。同上：讀出來擺着，前端拿它要的那一格。
        signature: Option<SignatureHelp>,
        /// A rename's answer: the edits it makes.
        edits: Vec<TextEdit>,
        /// A code action's answer: what is on offer.
        actions: Vec<Action>,
        /// A `documentSymbol` or `workspace/symbol` answer.
        symbols: Vec<Symbol>,
        /// A `documentHighlight` answer: spans in the file asked about.
        spans: Vec<Span>,
        /// What the server said when it refused (`error.message`), as a
        /// rename refuses a keyword.
        error: Option<String>,
        /// A tinymist command's answer, read for the page window.
        executed: Option<Executed>,
    },
    /// **The server asks us to change files** (`workspace/applyEdit`), the way
    /// a code action that is a command finishes.
    ApplyEdit { id: String, edits: Vec<TextEdit> },
    /// **服務器說它在忙，或者忙完了**（`$/progress`）。
    ///
    /// `token` 是那一件活自己的號碼，`begin` 開一件、`end` 關一件（`report`
    /// 不算開也不算關）。轉圈那八個點數的就是**還開着幾件**。
    ///
    /// Warning: **一定要宣告 `window.workDoneProgress`，不然一條都收不到**
    /// （量過：宣告之前三十秒零條；宣告之後起一次 rust-analyzer 是
    /// 221 條，`begin` 十五次 `end` 十五次，兩秒四收場）。
    Working {
        token: String,
        begin: bool,
        end: bool,
    },
    /// Anything else: logs, an answer nobody is waiting for.
    Nothing,
}

/// **正在填的那一次調用，簽名長什麼樣**（`textDocument/signatureHelp`）：服務器
/// 給的每一個重載，與它說正在用的是哪一個。
///
/// Warning: **重載全留着，一次只畫一個。** 一行浮在光標旁邊是打字當口看得完的
/// 全部；疊起來畫十個重載，正在填的那一個就找不到了。換哪一個由編輯器記着
/// （`Alt-n`、`Alt-p`、`C-s`），底邊寫 `2/10`。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignatureHelp {
    /// 每一個重載，照服務器的次序。不會是空的：一個都没有的答案是 `None`。
    pub all: Vec<Signature>,
    /// **服務器說正在用的是第幾個**（`activeSignature`），没說就是 `None`。
    ///
    /// 編輯器拿它比上一次的答案：服務器改了主意纔跟着換，否則留着讀者自己
    /// 換到的那一個（helix 的 `handlers/signature_help.rs`）。
    pub active: Option<usize>,
}

impl From<Signature> for SignatureHelp {
    /// One signature, which is the one in use.
    fn from(one: Signature) -> Self {
        Self {
            all: vec![one],
            active: None,
        }
    }
}

/// **一個重載**：簽名那一行、正在填的參數，以及兩段說明。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signature {
    /// 那一行本身，例如 `fn push(&mut self, value: T)`。空的 ＝ 没有簽名可畫，
    /// 只有說明（`println!(` 回空之後退到 hover 的那一段，見
    /// `Editor::show_signature_from_doc`）——說明是散文，不許當代碼上色。
    pub label: String,
    /// **正在填第幾個參數**，以及它在 `label` 裏的哪一段（字符下標，不是字節）。
    ///
    /// `None` ＝ 服務器没說、說的那一個不在參數表裏，或者說的是一個這一頭對
    /// 不上的形狀。畫的那一頭拿它把那一段加重——「填到哪了」正是這一則存在的
    /// 理由；對不上就寧可不加重。
    pub active: Option<(usize, usize)>,
    /// 這個重載自己的說明（`SignatureInformation.documentation`）。
    pub doc: Option<Doc>,
    /// 正在填的那個參數的說明（`ParameterInformation.documentation`）。
    pub param_doc: Option<Doc>,
}

/// **一段說明，與它是不是 Markdown。**
///
/// Warning: **裸字串是純文本**，與 hover 的 `MarkedString` 相反：協議裏
/// `documentation` 是 `string | MarkupContent`，字串那一種没說是 Markdown。
/// `MarkupContent` 照它自己的 `kind`。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Doc {
    pub text: String,
    pub markdown: bool,
}

/// **簽名那一扇畫的東西**：正文，正文裏哪幾行是代碼、帶什麼顏色，以及正在填
/// 的那個參數在第幾行的哪一段。
///
/// 正文先是簽名（一行或幾行），空一行，然後是那個參數的說明，再空一行，是這個
/// 重載說明的頭一段。
///
/// Warning: **答案來的時候算一次，存着**，同 [`Told::colour`]：浮窗每一幀都畫，
/// 而裏面的代碼不變。換重載是一次按鍵，那時重算一次。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignatureShown {
    /// 整扇的正文。簽名那幾行不是 Markdown：它們全在 [`Self::code`] 裏。
    pub text: String,
    /// **哪幾行照字面畫，帶什麼顏色**（[`CodeLine`]）。簽名那幾行帶它的語法的
    /// 顏色；純文本的說明也在這裏，一行一條、一段顏色都没有——照字面畫，不
    /// 當 Markdown 讀；Markdown 的說明只有它代碼塊那幾行在這裏。
    pub code: Vec<CodeLine>,
    /// 正文的頭幾行是簽名；`0` ＝ 没有簽名，只有說明。
    pub label_rows: usize,
    /// **正在填的那個參數**：正文的第幾行，那一行的第幾到第幾個字。
    pub accent: Option<(usize, usize, usize)>,
    /// 畫的是第幾個重載（從 0 數），共幾個。
    pub nth: usize,
    pub of: usize,
}

impl SignatureShown {
    /// 簽名那幾行，不帶說明。
    pub fn label(&self) -> String {
        self.text
            .split('\n')
            .take(self.label_rows)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Signature {
    /// **這一個重載畫成什麼樣**：簽名照 `page` 的語法上色（這一頁的語言；
    /// `None` 是一頁不是代碼，整行畫成行內代碼的那一種墨），底下是參數的說明，
    /// 再底下是重載說明的頭一段，還有就單排一個 `…`。全文留給 `空格 k`／`空格 K`。
    ///
    /// Warning: **簽名不當 Markdown 讀。** `*mut T`、`_: T` 在 Markdown 眼裏是強調，
    /// 一渲染就少兩個星號——而它是代碼。所以它不過 `inline_fenced`，一行一條
    /// [`CodeLine`] 照字面畫。
    pub fn shown(&self, page: Option<crate::code::Language>) -> SignatureShown {
        let mut rows: Vec<String> = Vec::new();
        let mut code: Vec<CodeLine> = Vec::new();
        // The label's lines as the server wrote them, and as they are drawn:
        // without the `\r` of a `\r\n`, which the server's offsets still count.
        let raw: Vec<&str> = match self.label.is_empty() {
            true => Vec::new(),
            false => self.label.split('\n').collect(),
        };
        let lines: Vec<String> = raw
            .iter()
            .map(|line| line.trim_end_matches('\r').to_string())
            .collect();
        for (row, (line, spans)) in lines.iter().zip(label_colours(&lines, page)).enumerate() {
            code.push(CodeLine {
                line: row,
                from: 0,
                to: line.chars().count(),
                spans,
            });
            rows.push(line.clone());
        }
        let label_rows = rows.len();
        // The parameter on the line it starts on, cut at that line's end: a
        // part that starts on a line break starts on the line after it.
        let accent = self.active.and_then(|(from, to)| {
            let (mut from, mut seen) = (from, 0usize);
            for (row, (raw, line)) in raw.iter().zip(&lines).enumerate() {
                let (whole, len) = (raw.chars().count(), line.chars().count());
                if from < seen + len {
                    let (a, b) = (from - seen, to.saturating_sub(seen).min(len));
                    return (a < b).then_some((row, a, b));
                }
                // The break, and a `\r` before it, are characters of the label.
                seen += whole + 1;
                from = from.max(seen);
            }
            None
        });
        let said = |doc: &Doc, text: &str, rows: &mut Vec<String>, code: &mut Vec<CodeLine>| {
            if !rows.is_empty() {
                rows.push(String::new());
            }
            let first = rows.len();
            let (text, fences) = match doc.markdown {
                true => inline_fenced(text),
                false => {
                    let lines: Vec<&str> = text
                        .trim_end()
                        .lines()
                        .skip_while(|l| l.trim().is_empty())
                        .collect();
                    (lines.join("\n"), Vec::new())
                }
            };
            for (n, line) in text.split('\n').enumerate() {
                if !doc.markdown {
                    code.push(CodeLine {
                        line: first + n,
                        from: 0,
                        to: line.chars().count(),
                        spans: Vec::new(),
                    });
                }
                rows.push(line.to_string());
            }
            code.extend(
                fences
                    .iter()
                    .flat_map(|fence| paint(fence, page))
                    .map(|line| CodeLine {
                        line: line.line + first,
                        ..line
                    }),
            );
        };
        if let Some(doc) = &self.param_doc {
            said(doc, &doc.text, &mut rows, &mut code);
        }
        if let Some(doc) = &self.doc {
            if let Some(paragraph) = first_paragraph(&doc.text) {
                said(doc, &paragraph, &mut rows, &mut code);
            }
        }
        SignatureShown {
            text: rows.join("\n"),
            code,
            label_rows,
            accent,
            nth: 0,
            of: 1,
        }
    }
}

/// **簽名那幾行的顏色**，照 `page` 的語法；没有語法就一整行行內代碼的墨。
///
/// Warning: **Typst 的簽名是代碼，不是標記**：tinymist 送的 `text(fill: color, …) -> content`
/// 照 Typst 的語法讀是一句散文。包進一個 `#{…}` 它纔整句是代碼——只墊一個 `#`
/// 的話，括號一關，後面的 ` -> content` 又回到標記裏。讀完把第一行的顏色往回
/// 挪兩格，末一行的 `}` 不在任何一行的字裏。
fn label_colours(
    lines: &[String],
    page: Option<crate::code::Language>,
) -> Vec<Vec<crate::markdown::Span>> {
    let whole = |line: &String| {
        let len = line.chars().count();
        match len {
            0 => Vec::new(),
            _ => vec![crate::markdown::Span {
                start: 0,
                end: len,
                kind: crate::markdown::Kind::Code,
                construct: 0,
                depth: 0,
            }],
        }
    };
    let Some(language) = page else {
        return lines.iter().map(whole).collect();
    };
    let typst = language == crate::code::Language::Typst;
    let mut read: Vec<String> = lines.to_vec();
    if typst {
        if let Some(first) = read.first_mut() {
            first.insert_str(0, "#{");
        }
        if let Some(last) = read.last_mut() {
            last.push('}');
        }
    }
    let mut painted = crate::code::highlight(language, &read);
    if let (true, Some(first)) = (typst, painted.first_mut()) {
        *first = first
            .iter()
            .filter(|s| s.end > 2)
            .map(|s| crate::markdown::Span {
                start: s.start.max(2) - 2,
                end: s.end - 2,
                ..*s
            })
            .collect();
    }
    painted
        .into_iter()
        .zip(lines)
        .map(|(spans, line)| {
            let len = line.chars().count();
            spans
                .into_iter()
                .filter(|s| s.start < len && s.start < s.end)
                .map(|s| crate::markdown::Span {
                    end: s.end.min(len),
                    ..s
                })
                .collect()
        })
        .collect()
}

/// **One thing the server says could come next** (#53 ④).
///
/// Warning: **`label` is what is shown and `insert` is what is typed, and they are
/// not the same string.** A method comes back labelled `count()` and inserted
/// as `count`; a field of a struct is labelled `text: &str` and inserted as
/// `text`. Showing the insert text makes the list useless to read; inserting
/// the label puts the type annotation into the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// What the list shows.
    pub label: String,
    /// What goes into the file.
    pub insert: String,
    /// 「method」「field」「keyword」… — the server's own number, kept as a
    /// number because the names are this crate's business only when they are
    /// drawn. `0` for an item that did not say.
    pub kind: i64,
    /// The type, the signature, the module it comes from — one short line the
    /// server offers *about* the item. `None` when it offered none.
    pub detail: Option<String>,
    /// **What the server filters this item by** (`filterText`),
    /// when it is not the label. rust-analyzer's label for a function is
    /// `to_string()`, and a list narrowed by the label alone would lose items
    /// the server meant to match. See [`Offer::filter_text`].
    pub filter: Option<String>,
    /// **How much of what is already typed this replaces** — which line, and
    /// the two UTF-16 code-unit columns on it.
    ///
    /// Warning: **The line is carried, not assumed.** Reading only
    /// `start.character` and `end.character` would have the caller apply those
    /// two columns to **whatever line the caret is on**, and a server whose
    /// range is one line up — a multi-line edit, or an item computed against a
    /// stale copy — would silently cut an arbitrary span out of the line being
    /// typed. A range that spans two lines is refused
    /// here rather than flattened: this field's whole contract is 「how much of
    /// *this* word」, and nothing in the caller can honour more.
    ///
    /// Warning: **The server decides this, not the editor.** `self.co` completing to
    /// `count` replaces `co` — three characters back from the caret, or two,
    /// or none, depending on what the server thinks the word is. Guessing it
    /// with the editor's own idea of a word is right for `co` and wrong for
    /// `a.b`, `#[der`, `'lifet` and every language whose words are not this
    /// language's words. `None` when the server sent no edit range, and then
    /// the caller replaces nothing.
    pub replacing: Option<Replacing>,
    /// The server marks it deprecated (`deprecated`, or the `Deprecated`
    /// tag); the panel crosses it out, as helix does.
    pub deprecated: bool,
}

/// `CompletionItemKind.File`.
pub const KIND_FILE: i64 = 17;
/// `CompletionItemKind.Folder`.
pub const KIND_FOLDER: i64 = 19;
/// **A symbolic link**, which path completion names as helix's does. Not one
/// of the protocol's kinds, which are numbered from 1.
pub const KIND_LINK: i64 = -1;

impl Offer {
    /// What the typed word is matched against: the server's `filterText`, or
    /// the label (helix's `filter_text`).
    pub fn filter_text(&self) -> &str {
        self.filter.as_deref().unwrap_or(&self.label)
    }
}

/// The span one completion item overwrites: a line, and two columns on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Replacing {
    /// Which line the server meant, counted from zero as LSP counts.
    pub line: usize,
    /// Where the span starts and ends on it, in **UTF-16 code units**.
    pub from: usize,
    pub to: usize,
}

/// Read one message.
///
/// **Never fails.** A server is another program, and the only useful response
/// to a message this does not understand is to carry on — a parse error that
/// stopped the editor would make every server's quirk into a crash.
pub fn read(message: &str, initialize_id: i64) -> Notice {
    read_with(message, initialize_id, None)
}

/// [`read`], for a server that was given a `config`: a
/// `workspace/configuration` request is answered from it, each item with
/// the part its `section` names (`a.b` is `config.a.b`, no section is the
/// whole table) and `null` where there is no such part, as helix answers.
pub fn read_with(
    message: &str,
    initialize_id: i64,
    settings: Option<&serde_json::Value>,
) -> Notice {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(message) else {
        return Notice::Nothing;
    };
    let method = value.get("method").and_then(|m| m.as_str());
    // 這一頭發出去的號碼一律是數字，所以「回答」那兩檔照數字讀；**服務器自己發
    // 來的請求**那一檔不是這一頭取的名字，字串也認（見 [`Notice::Asked`]）。
    let asked = match value.get("id") {
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        Some(serde_json::Value::String(text)) => {
            Some(serde_json::Value::String(text.clone()).to_string())
        }
        _ => None,
    };
    let id = value.get("id").and_then(|i| i.as_i64());
    match (method, id) {
        (None, Some(id)) if id == initialize_id => Notice::Ready {
            signature_triggers: value
                .pointer("/result/capabilities/signatureHelpProvider/triggerCharacters")
                .and_then(|t| t.as_array())
                .map(|all| {
                    all.iter()
                        .filter_map(|t| t.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            name: value
                .pointer("/result/serverInfo/name")
                .and_then(|n| n.as_str())
                .map(str::to_string),
            version: value
                .pointer("/result/serverInfo/version")
                .and_then(|v| v.as_str())
                .map(str::to_string),
        },
        (Some("textDocument/publishDiagnostics"), _) => said(&value),
        (Some("$/progress"), _) => working(&value),
        (Some("workspace/applyEdit"), _) if asked.is_some() => Notice::ApplyEdit {
            id: asked.unwrap_or_default(),
            edits: workspace_edit(value.pointer("/params/edit")),
        },
        // A request from the server: it has both a method *and* an id.
        (Some(method), Some(id)) => Notice::Asked {
            id: asked.unwrap_or_else(|| id.to_string()),
            result: nothing_for(method, &value, settings),
        },
        // 號碼是字串的請求——同上一檔，只是號碼不是數字。
        (Some(method), None) if asked.is_some() => Notice::Asked {
            id: asked.unwrap_or_default(),
            result: nothing_for(method, &value, settings),
        },
        // An answer to something we sent: an id and no method.
        (None, Some(id)) => Notice::Answer {
            id,
            places: places(value.get("result")),
            told: told(value.get("result")),
            offers: offers(value.get("result")),
            incomplete: value
                .get("result")
                .and_then(|r| r.get("isIncomplete"))
                .and_then(|i| i.as_bool())
                .unwrap_or(false),
            signature: signature(value.get("result")),
            edits: match value.get("result") {
                Some(serde_json::Value::Array(many)) => bare_edits(many),
                other => workspace_edit(other),
            },
            actions: actions(value.get("result")),
            symbols: symbols(value.get("result")),
            spans: spans(value.get("result")),
            error: value
                .pointer("/error/message")
                .and_then(|m| m.as_str())
                .map(|m| m.trim().to_string()),
            executed: executed(value.get("result")),
        },
        _ => Notice::Nothing,
    }
}

/// **A `TextEdit[]` with no file named** — a formatting answer, about the
/// file asked; the caller fills the path in.
fn bare_edits(many: &[serde_json::Value]) -> Vec<TextEdit> {
    let one = |edit: &serde_json::Value| -> Option<TextEdit> {
        let at = |key: &str, end: &str| -> Option<usize> {
            edit.pointer(&format!("/range/{key}/{end}"))?
                .as_u64()
                .map(|n| n as usize)
        };
        Some(TextEdit {
            path: PathBuf::new(),
            from: (at("start", "line")?, at("start", "character")?),
            to: (at("end", "line")?, at("end", "character")?),
            text: edit.get("newText")?.as_str()?.to_string(),
        })
    };
    many.iter().filter_map(one).collect()
}

/// **A `WorkspaceEdit`, flattened to edits**: `changes` (a map of URI to
/// edits) or `documentChanges` (a list of per-file edits). Creating, renaming
/// and deleting files are left out — nothing this editor asks for makes them.
fn workspace_edit(value: Option<&serde_json::Value>) -> Vec<TextEdit> {
    let Some(value) = value.filter(|v| v.is_object()) else {
        return Vec::new();
    };
    let one = |path: &Path, edit: &serde_json::Value| -> Option<TextEdit> {
        let at = |key: &str, end: &str| -> Option<usize> {
            edit.pointer(&format!("/range/{key}/{end}"))?
                .as_u64()
                .map(|n| n as usize)
        };
        Some(TextEdit {
            path: path.to_path_buf(),
            from: (at("start", "line")?, at("start", "character")?),
            to: (at("end", "line")?, at("end", "character")?),
            text: edit.get("newText")?.as_str()?.to_string(),
        })
    };
    let mut out = Vec::new();
    if let Some(changes) = value.get("changes").and_then(|c| c.as_object()) {
        for (uri, edits) in changes {
            let Some(path) = path_of(uri) else { continue };
            for edit in edits.as_array().into_iter().flatten() {
                out.extend(one(&path, edit));
            }
        }
    }
    for change in value
        .get("documentChanges")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
    {
        let Some(path) = change
            .pointer("/textDocument/uri")
            .and_then(|u| u.as_str())
            .and_then(path_of)
        else {
            continue;
        };
        for edit in change
            .get("edits")
            .and_then(|e| e.as_array())
            .into_iter()
            .flatten()
        {
            out.extend(one(&path, edit));
        }
    }
    out
}

/// **A `codeAction` answer**: each entry a `CodeAction` (a title, an edit, a
/// command) or a bare `Command`. One the server marks `disabled` is left out.
fn actions(result: Option<&serde_json::Value>) -> Vec<Action> {
    let Some(list) = result.and_then(|r| r.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter(|entry| entry.get("disabled").is_none())
        .filter_map(|entry| {
            let title = entry.get("title")?.as_str()?.to_string();
            // A bare `Command` has its command as a string; a `CodeAction`
            // has a `Command` object there.
            let command = match entry.get("command") {
                Some(serde_json::Value::String(name)) => Some((
                    name.clone(),
                    entry
                        .get("arguments")
                        .map(|a| a.to_string())
                        .unwrap_or_else(|| "[]".to_string()),
                )),
                Some(object) => object.get("command").and_then(|c| c.as_str()).map(|name| {
                    (
                        name.to_string(),
                        object
                            .get("arguments")
                            .map(|a| a.to_string())
                            .unwrap_or_else(|| "[]".to_string()),
                    )
                }),
                None => None,
            };
            let edits = workspace_edit(entry.get("edit"));
            (!edits.is_empty() || command.is_some()).then_some(Action {
                title,
                edits,
                command,
                server: String::new(),
            })
        })
        .collect()
}

/// `$/progress` — 一件活開了還是完了。
///
/// `token` 可以是字串也可以是數字（協議兩種都許），這裏一律當字串記。看不懂的
/// 形狀回 [`Notice::Nothing`]——一條進度消息讀不出來，不是停下來的理由。
fn working(value: &serde_json::Value) -> Notice {
    let Some(params) = value.get("params") else {
        return Notice::Nothing;
    };
    let token = match params.get("token") {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => return Notice::Nothing,
    };
    let kind = params
        .get("value")
        .and_then(|v| v.get("kind"))
        .and_then(|k| k.as_str());
    match kind {
        Some("begin") => Notice::Working {
            token,
            begin: true,
            end: false,
        },
        Some("end") => Notice::Working {
            token,
            begin: false,
            end: true,
        },
        // `report` 只是說「還在忙」，開着的那一件還開着。
        Some("report") => Notice::Working {
            token,
            begin: false,
            end: false,
        },
        _ => Notice::Nothing,
    }
}

/// The places in a `textDocument/definition` answer.
///
/// Warning: **Three shapes, all of them legal.** The specification lets a server
/// answer with one `Location`, an array of them, or an array of
/// `LocationLink` (which spells the range `targetSelectionRange` instead) —
/// and servers really do differ: `rust-analyzer` sends `LocationLink`, others
/// send a bare `Location`. Reading only one shape works until the day somebody
/// uses the other server.
/// A span of the file a question was about: (line, UTF-16 column) at each
/// end, as the wire has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub from: (usize, usize),
    pub to: (usize, usize),
}

/// **What a tinymist command answered**, read for the page window.
/// Typed here for the reason [`Notice::Answer`] is: the shape
/// is this crate's business.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Executed {
    /// `tinymist.exportPng` with `write: false`: each page made, by its index
    /// from 0, with the PNG still in base64; and how many pages the document
    /// has, when it says. A page past the end comes back as no pages.
    Pages {
        total: Option<usize>,
        pages: Vec<(usize, String)>,
    },
    /// `tinymist.doStartPreview`: the loopback port of the task's data plane.
    Preview { data_plane: u16 },
}

/// Read [`Executed`] off an answer's `result`, if it is one of the two.
fn executed(result: Option<&serde_json::Value>) -> Option<Executed> {
    let result = result?;
    if let Some(port) = result.get("dataPlanePort").and_then(|p| p.as_u64()) {
        return u16::try_from(port)
            .ok()
            .map(|data_plane| Executed::Preview { data_plane });
    }
    // `total_pages` as tinymist writes it today (an untagged enum's fields
    // keep their Rust names), `totalPages` should it ever be renamed.
    let total = result
        .get("total_pages")
        .or_else(|| result.get("totalPages"))
        .and_then(|n| n.as_u64())
        .map(|n| n as usize);
    if let Some(items) = result.get("items").and_then(|i| i.as_array()) {
        let pages = items
            .iter()
            .filter_map(|item| {
                Some((
                    item.get("page")?.as_u64()? as usize,
                    item.get("data")?.as_str()?.to_string(),
                ))
            })
            .collect();
        return Some(Executed::Pages { total, pages });
    }
    // A document exported as one piece: the data at the top.
    let data = result.get("data")?.as_str()?;
    Some(Executed::Pages {
        total,
        pages: vec![(0, data.to_string())],
    })
}

/// **A `DocumentHighlight[]`**: ranges with no file named, which is what
/// tells them from a reference's `Location` and an edit's `TextEdit`.
fn spans(result: Option<&serde_json::Value>) -> Vec<Span> {
    let Some(serde_json::Value::Array(many)) = result else {
        return Vec::new();
    };
    let one = |value: &serde_json::Value| -> Option<Span> {
        if value.get("uri").is_some()
            || value.get("targetUri").is_some()
            || value.get("newText").is_some()
        {
            return None;
        }
        let at = |end: &str| -> Option<(usize, usize)> {
            let point = value.pointer(&format!("/range/{end}"))?;
            Some((
                point.get("line")?.as_u64()? as usize,
                point.get("character")?.as_u64()? as usize,
            ))
        };
        Some(Span {
            from: at("start")?,
            to: at("end")?,
        })
    };
    many.iter().filter_map(one).collect()
}

fn places(result: Option<&serde_json::Value>) -> Vec<Place> {
    let one = |value: &serde_json::Value| -> Option<Place> {
        // `LocationLink` names the file `targetUri` and the spot
        // `targetSelectionRange`; `Location` calls them `uri` and `range`.
        let uri = value
            .get("uri")
            .or_else(|| value.get("targetUri"))?
            .as_str()?;
        let range = value
            .get("range")
            .or_else(|| value.get("targetSelectionRange"))
            .or_else(|| value.get("targetRange"))?;
        let at = range.get("start")?;
        Some(Place {
            path: path_of(uri)?,
            line: at.get("line")?.as_u64()? as usize,
            utf16_column: at.get("character").and_then(|c| c.as_u64()).unwrap_or(0) as usize,
        })
    };
    match result {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(serde_json::Value::Array(many)) => many.iter().filter_map(one).collect(),
        Some(value) => one(value).into_iter().collect(),
    }
}

/// What a `textDocument/hover` answer says, as plain text (#53 ③).
///
/// Warning: **Three shapes again, and one of them is deprecated but still sent.**
/// `contents` is a `MarkupContent` (`{kind, value}`), a `MarkedString` (a bare
/// string, or `{language, value}`), or an array of `MarkedString`.
///
/// The value is Markdown, **and it stays Markdown** — this editor sets
/// Markdown for a living, and the float draws it with the same inks the page
/// does.
/// Only the block shapes a one-paragraph float cannot hold are rewritten, and
/// each is rewritten into the Markdown that *means the same thing inline*:
/// a fenced block becomes one `` `code` `` span a line, and a `---` rule
/// becomes the blank line it was standing in for.
fn told(result: Option<&serde_json::Value>) -> Option<Told> {
    // `(text, markdown)`. Warning: **`kind` is the server's own word for what it
    // sent** — see [`Told::markdown`].
    fn one(value: &serde_json::Value) -> Option<(String, bool)> {
        match value {
            // A bare `MarkedString`: the specification says Markdown.
            serde_json::Value::String(text) => Some((text.clone(), true)),
            // Both `MarkupContent` and the old `{language, value}` keep the
            // text under `value`. The old shape is a code block, so it becomes
            // the fence it stands for, named as the server named it; the new
            // one says which it is.
            _ => {
                let text = value.get("value")?.as_str()?.to_string();
                if let Some(language) = value.get("language").and_then(|l| l.as_str()) {
                    return Some((fenced_as(&text, language), true));
                }
                let plain = value.get("kind").and_then(|k| k.as_str()) == Some("plaintext");
                Some((text, !plain))
            }
        }
    }
    let contents = result?.get("contents")?;
    let (raw, markdown) = match contents {
        serde_json::Value::Array(many) => {
            let parts: Vec<(String, bool)> = many.iter().filter_map(one).collect();
            if parts.is_empty() {
                return None;
            }
            // One array, one answer: it is Markdown unless every part is plain.
            let markdown = parts.iter().any(|(_, md)| *md);
            // Warning: **A part that leaves a fence open is closed where it
            // ends**, or the next part's fences would read the wrong way
            // round: its code as prose and its prose as code.
            let text: Vec<String> = parts
                .iter()
                .map(|(t, md)| match *md && fence_left_open(t) {
                    true => format!("{}\n```", t.trim_end()),
                    false => t.clone(),
                })
                .collect();
            (text.join("\n\n"), markdown)
        }
        value => one(value)?,
    };
    // Warning: **`inline` rewrites Markdown, so plain text must not go through it**
    // — it would eat a line of three dashes and put backticks round a table
    // drawn in ASCII. Plain text is set as it came.
    let (text, fences) = match markdown {
        true => inline_fenced(&raw),
        false => (raw.trim_end().to_string(), Vec::new()),
    };
    let over = result.and_then(|r| r.get("range")).and_then(|range| {
        let spot = |which: &str| {
            let at = range.get(which)?;
            Some((
                at.get("line")?.as_u64()? as usize,
                at.get("character")?.as_u64()? as usize,
            ))
        };
        Some(Over {
            from: spot("start")?,
            to: spot("end")?,
        })
    });
    match text.is_empty() {
        true => None,
        false => {
            let mut told = Told {
                text,
                markdown,
                over,
                fences,
                code: Vec::new(),
            };
            told.colour(None);
            Some(told)
        }
    }
}

/// **What a server said, and whether it said it in Markdown.**
///
/// Warning: **The `kind` field is not decoration.** Reading `value` out of a
/// `MarkupContent` and throwing the `kind` beside it away would set every
/// answer with the Markdown inks — a server that only speaks plain text would
/// have its `*` turned into emphasis and its `#` into a heading.
/// `contentFormat` asks for Markdown first (see [`initialize`]),
/// which is what most servers will then send; this is for the ones that
/// cannot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Told {
    pub text: String,
    /// Whether [`Self::text`] is Markdown and should be set with its inks.
    pub markdown: bool,
    /// **這一則說的是哪一段**（LSP 的 `Hover.range`）。
    ///
    /// 協議說它是可選的，而兩家都給：量過，rust-analyzer 與 mojo-lsp-server
    /// 回的都正好是光標底下那個名字的起訖。給了它，「光標還在同一個東西上」
    /// 就是一個問得出口的問題——不必拿「還在同一個字符上」去猜。
    ///
    /// 行與 **UTF-16 列**，兩頭都照服務器說的，換算留給編輯器（它手上纔有正文）。
    pub over: Option<Over>,
    /// **The code blocks the answer held**, as they were written, so that
    /// their lines can be coloured by their own grammar ([`Self::colour`]).
    pub fences: Vec<Fence>,
    /// **The colours of the lines of [`Self::text`] that are code**, from
    /// [`Self::fences`]. A code line of a fence whose language has no grammar
    /// here is not in it, and is drawn in the one ink of inline code.
    pub code: Vec<CodeLine>,
}

/// **One code block of a hover answer**: what its opening fence named, its
/// lines as written, and where each of them stands in [`Told::text`].
///
/// Warning: **The block is parsed whole, blank lines and all**, though a blank
/// line takes no line of the text: a grammar reads a line by what stands above
/// it, and a signature split over three lines is one signature.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fence {
    /// The word after the opening fence (`mojo`, `rust`), empty when it named
    /// none.
    pub tag: String,
    pub lines: Vec<String>,
    /// For each of [`Self::lines`], the line of the text it is written on and
    /// the character the code starts at there (`1` past the backtick that
    /// makes it inline code, `0` when it stands bare); `None` for a blank line.
    pub at: Vec<Option<(usize, usize)>>,
}

/// **One line of [`Told::text`] that is code, and its colours.**
///
/// `from..to` is the code within the line, in characters; what is outside it
/// is the pair of backticks that made it inline code and is not drawn. The
/// runs are in the line's own characters, ready to lay over it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeLine {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub spans: Vec<crate::markdown::Span>,
}

impl Told {
    /// **Colour the code blocks by the grammar each names**, or by `page`'s
    /// for a block that names none: an answer about a Mojo file that writes
    /// a bare fence is writing Mojo. A name with no grammar here leaves the
    /// block uncoloured.
    ///
    /// Done once, when the answer comes, and kept: the float is drawn every
    /// frame and the code in it does not change.
    pub fn colour(&mut self, page: Option<crate::code::Language>) {
        self.code = self
            .fences
            .iter()
            .flat_map(|fence| paint(fence, page))
            .collect();
    }

    /// [`Self::colour`] with `page`, for a chain. Only a block that names no
    /// language can come out differently, so only those are coloured again:
    /// a block that names its language keeps what `told` gave it, and
    /// nothing is parsed twice.
    pub fn coloured(mut self, page: Option<crate::code::Language>) -> Self {
        let untagged = |fence: &&Fence| fence.tag.trim().is_empty();
        if !self.fences.iter().any(|f| untagged(&f)) {
            return self;
        }
        let again: std::collections::HashSet<usize> = self
            .fences
            .iter()
            .filter(untagged)
            .flat_map(|f| f.at.iter().flatten().map(|&(row, _)| row))
            .collect();
        self.code.retain(|line| !again.contains(&line.line));
        self.code.extend(
            self.fences
                .iter()
                .filter(untagged)
                .flat_map(|fence| paint(fence, page)),
        );
        self.code.sort_by_key(|line| line.line);
        self
    }
}

/// **The colours of one block's lines**, by the grammar its tag names or, for
/// a block that names none, by `page`'s. Nothing for a name with no grammar.
fn paint(fence: &Fence, page: Option<crate::code::Language>) -> Vec<CodeLine> {
    let language = match fence.tag.trim().is_empty() {
        true => page,
        false => crate::code::Language::from_info(&fence.tag),
    };
    let Some(language) = language else {
        return Vec::new();
    };
    let painted = crate::code::highlight(language, &fence.lines);
    let mut code = Vec::new();
    for ((line, at), spans) in fence.lines.iter().zip(&fence.at).zip(painted) {
        let Some((row, from)) = *at else { continue };
        let len = line.chars().count();
        let spans = spans
            .into_iter()
            .filter(|s| s.start < len && s.start < s.end)
            .map(|s| crate::markdown::Span {
                start: s.start + from,
                end: s.end.min(len) + from,
                ..s
            })
            .collect();
        code.push(CodeLine {
            line: row,
            from,
            to: from + len,
            spans,
        });
    }
    code
}

/// 一段正文，行與 UTF-16 列——[`Told::over`] 的那個範圍。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over {
    pub from: (usize, usize),
    pub to: (usize, usize),
}

impl From<String> for Told {
    /// Markdown, which is what every shape but an explicit `plaintext` means.
    fn from(text: String) -> Self {
        Self {
            text,
            markdown: true,
            ..Self::default()
        }
    }
}

impl From<&str> for Told {
    fn from(text: &str) -> Self {
        Self::from(text.to_string())
    }
}

/// **Whether a fence opened in `text` is still open at its end.**
fn fence_left_open(text: &str) -> bool {
    text.lines().filter(|line| is_fence(line)).count() % 2 == 1
}

fn is_fence(line: &str) -> bool {
    let start = line.trim();
    start.starts_with("```") || start.starts_with("~~~")
}

/// **The old `{language, value}` shape as the fence it stands for.**
///
/// A value that already holds its own fence is not fenced again, which would
/// turn its code inside out; its first fence gets the language when it names
/// none.
fn fenced_as(value: &str, language: &str) -> String {
    let lines: Vec<&str> = value.lines().collect();
    match lines.iter().position(|line| is_fence(line)) {
        None => format!("```{language}\n{}\n```", value.trim_end()),
        Some(at) => {
            let line = lines[at].trim();
            let named = !line.trim_start_matches(['`', '~']).trim().is_empty();
            let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            if !named {
                out[at] = format!("{line}{language}");
            }
            out.join("\n")
        }
    }
}

/// A hover answer's Markdown, in the shapes a one-paragraph float can set.
/// See [`told`].
/// **把 HTML 實體還原成字**。
///
/// hover 面板上不許畫出 `&nbsp;&nbsp;A string showing…`。那種實體是**服務器
/// 自己寫的**——`mojo-lsp-server` 把文檔字符串的縮進寫成了 `&nbsp;`，而
/// VS Code 把 hover 當 HTML 畫，所以在那邊看不出來。
///
/// Markdown 收內聯 HTML，實體是它的一部分，所以「照字面畫出來」是**我們**這一頭
/// 的毛病。helix 走 `pulldown_cmark`，而那個庫把實體解成文本（`&nbsp;` → U+00A0）
/// 再交給它畫——這一支做的是同一件事。
///
/// Warning: **圍欄裏不解。** CommonMark 說代碼塊裏的 `&lt;` 就是那五個字符，
/// `pulldown_cmark` 也是這麼做的；呼叫處只對圍欄外的行叫這一支。
///
/// 只認真會出現的那幾個 ＋ 數字實體。一整張 HTML 實體表不值得為一行懸停文字背。
fn entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // 一個實體最長也就 `&#x10FFFF;` 這種長度，不必掃到天邊。
        let end = rest[1..].find(';').map(|n| n + 2).filter(|&n| n <= 10);
        let Some(end) = end else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let body = &rest[1..end - 1];
        let got = match body {
            "nbsp" => Some('\u{a0}'),
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => match body.strip_prefix('#') {
                Some(number) => match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok().and_then(char::from_u32),
                    None => number.parse().ok().and_then(char::from_u32),
                },
                None => None,
            },
        };
        match got {
            Some(c) => {
                out.push(c);
                rest = &rest[end..];
            }
            // 認不得的原樣留着——一句話裏的 `&` 不是實體的時候遠比是的時候多。
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
fn inline(raw: &str) -> String {
    inline_fenced(raw).0
}

/// [`inline`]'s text, and the code blocks it held ([`Fence`]), with where each
/// of their lines landed in the text.
fn inline_fenced(raw: &str) -> (String, Vec<Fence>) {
    let mut out: Vec<String> = Vec::new();
    let mut fences: Vec<Fence> = Vec::new();
    // For each code line, the line of `out` it went to and where its code
    // starts there.
    let mut went: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut fenced = false;
    for line in raw.lines() {
        let bare = line.trim_end();
        let start = bare.trim_start();
        if start.starts_with("```") || start.starts_with("~~~") {
            fenced = !fenced;
            if fenced {
                let tag = start.trim_start_matches(['`', '~']).trim().to_string();
                fences.push(Fence {
                    tag,
                    ..Fence::default()
                });
                went.push(Vec::new());
            }
            continue;
        }
        if fenced {
            if let (Some(fence), Some(went)) = (fences.last_mut(), went.last_mut()) {
                fence.lines.push(bare.to_string());
                let from = match bare.contains('`') {
                    true => 0,
                    false => 1,
                };
                went.push((out.len(), from));
            }
            // **The signature, and it is the most useful line in the answer.**
            // Backticks rather than a fence because the float sets *inline*
            // markup — and `` `fn counted(text: &str) -> usize` `` is the same
            // code in the same ink, in a shape this editor already draws.
            // Where the fence's language has a grammar, [`Told::code`] gives
            // the line that grammar's colours over this ink.
            // Warning: A backtick inside the code would close the span early; a line
            // holding one is left bare rather than set wrong.
            out.push(match bare.contains('`') || bare.trim().is_empty() {
                true => bare.to_string(),
                false => format!("`{}`", bare.trim_end()),
            });
            continue;
        }
        // **A backslash ending a line is a hard line break**, and the line
        // ends here already: the mark goes, and a line that held nothing
        // else goes with it.
        let (bare, start) = match bare.strip_suffix('\\').filter(|rest| !rest.ends_with('\\')) {
            Some(rest) if rest.trim().is_empty() => continue,
            Some(rest) => (rest.trim_end(), rest.trim()),
            None => (bare, start),
        };
        match start {
            // A horizontal rule is how rust-analyzer separates the signature
            // from the documentation. One blank line says the same thing.
            "---" | "***" | "___" => out.push(String::new()),
            // **一個空標題**：`mojo-lsp-server` 在簽名和正文之間寫一行光禿禿的
            // `###`（從真的答覆裏量出來的）。它一個字都没說，而畫出
            // 來是一行灰色的井號，佔一行。當成空行。
            _ if start.trim_end_matches('#').is_empty() && start.starts_with('#') => {
                out.push(String::new())
            }
            _ => out.push(entities(bare)),
        }
    }
    // Runs of blank lines collapse, and the ends are trimmed: the fences and
    // rules that were dropped leave holes behind them.
    let mut text = String::new();
    let mut blank = true;
    // The line of the text each line of `out` became; `None` for a blank one.
    let mut landed: Vec<Option<usize>> = Vec::with_capacity(out.len());
    let mut row = 0usize;
    for line in &out {
        if line.is_empty() {
            blank = true;
            landed.push(None);
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
            row += 1;
            if blank {
                text.push('\n');
                row += 1;
            }
        }
        landed.push(Some(row));
        text.push_str(line);
        // Warning: **A line of `out` can hold more than one line of the
        // text**: `&#10;` in prose comes back as a line break, and every code
        // line under it is a line further down.
        row += line.matches('\n').count();
        blank = false;
    }
    for (fence, went) in fences.iter_mut().zip(went) {
        fence.at = went
            .into_iter()
            .map(|(at, from)| landed.get(at).copied().flatten().map(|row| (row, from)))
            .collect();
    }
    (text, fences)
}

/// What a `textDocument/completion` answer offers (#53 ④).
///
/// Warning: **Two shapes**: a bare array of items, or a `CompletionList` with them
/// under `items` (and an `isIncomplete` this step does not use — it means
/// 「ask again as they type」, which is a refinement of *when* to ask).
///
/// The list is taken in the order the server sent it. Warning: **Not sorted here**:
/// a server ranks its own offers (`sortText` is what it ranks them by, and it
/// is not always the label), and an editor that re-sorted would be overruling
/// the one party that knows the language.
fn offers(result: Option<&serde_json::Value>) -> Vec<Offer> {
    let items = match result {
        None | Some(serde_json::Value::Null) => return Vec::new(),
        Some(serde_json::Value::Array(many)) => many.clone(),
        Some(value) => match value.get("items").and_then(|i| i.as_array()) {
            Some(items) => items.clone(),
            None => return Vec::new(),
        },
    };
    items.iter().filter_map(one_offer).collect()
}

/// One `CompletionItem`. See [`offers`].
fn one_offer(item: &serde_json::Value) -> Option<Offer> {
    let label = item.get("label")?.as_str()?.to_string();
    // `textEdit` is both what to type and what to replace; `insertText` is
    // only what to type; the label is the fallback the specification names.
    let edit = item.get("textEdit").and_then(|e| {
        e.get("newText")
            .and_then(|t| t.as_str())
            .map(|text| (e, text))
    });
    let insert = match (edit, item.get("insertText").and_then(|t| t.as_str())) {
        (Some((_, text)), _) => text.to_string(),
        (None, Some(text)) => text.to_string(),
        (None, None) => label.clone(),
    };
    // **`insertTextFormat: 2` 是片段，照字面插進去就是往稿子裏寫 `${1:}`**。
    //
    // 這一頭報的是 `snippetSupport: false`（見 [`initialize`]），所以守規矩的服務
    // 器不會送片段來——可「不會送」靠的是對方守規矩，而這一條錯的代價是**在人的
    // 檔裏留下幾個他没打的字**。所以照實問一句，是片段就把洞填平。
    //
    // 不拿 `label` 兜底：rust-analyzer 的 label 是 `counted(…)`，那個省略號比
    // `${1:text}` 還糟。
    let insert = match item.get("insertTextFormat").and_then(|f| f.as_i64()) {
        Some(2) => without_the_holes(&insert),
        _ => insert,
    };
    let replacing = edit.and_then(|(e, _)| {
        // A `TextEdit` has `range`; an `InsertReplaceEdit` has `insert` and
        // `replace` instead, and **replace is the one that means 「the word
        // that is there now」**.
        let range = e
            .get("range")
            .or_else(|| e.get("replace"))
            .or_else(|| e.get("insert"))?;
        let at = |which: &str, part: &str| -> Option<usize> {
            Some(range.get(which)?.get(part)?.as_u64()? as usize)
        };
        let line = at("start", "line")?;
        // 跨行的範圍這一頭接不住——接住了也只能亂切。寧可當作「没給範圍」，
        // 那一檔的意思是「什麼都不蓋，只在光標處插入」。
        if at("end", "line")? != line {
            return None;
        }
        Some(Replacing {
            line,
            from: at("start", "character")?,
            to: at("end", "character")?,
        })
    });
    let filter = item
        .get("filterText")
        .and_then(|f| f.as_str())
        .filter(|f| *f != label)
        .map(str::to_string);
    Some(Offer {
        label,
        insert,
        kind: item.get("kind").and_then(|k| k.as_i64()).unwrap_or(0),
        detail: item
            .get("detail")
            .and_then(|d| d.as_str())
            .map(|d| d.replace('\n', " ").trim().to_string())
            .filter(|d| !d.is_empty()),
        filter,
        replacing,
        deprecated: item
            .get("deprecated")
            .and_then(|d| d.as_bool())
            .unwrap_or(false)
            || item
                .get("tags")
                .and_then(|t| t.as_array())
                .is_some_and(|tags| tags.iter().any(|t| t.as_i64() == Some(1))),
    })
}

/// **把一段片段裏的洞填平**，留下的是它的字面那一半。
///
/// `counted(${1:text})` → `counted(text)`，`println!("$0")` → `println!("")`。
/// 規矩照 LSP 的片段語法：`$n`／`${n}` 是個光標位置，没有字，去掉；
/// `${n:默認}` 留那個默認；`${n|甲,乙|}` 留頭一個；`\$`／`\}`／`\\` 是轉義，
/// 脫掉那條反斜線。
///
/// Warning: **這不是片段引擎**——它不給跳轉，只保證插進去的是字，不是語法。真要做
/// 跳轉是另一件事（報 `snippetSupport: true`、存一列洞、`Tab` 走），而那件事没做
/// 之前，這一支是那條「稿子裏不許出現没打過的字」的底線。
/// **一段 hover 裏的「正文第一段」**。
///
/// 簽名底下那一段說明（[`Signature::shown`]）與簽名回空時那一句回退（見
/// `Editor::show_signature_from_doc`）用的：浮在正在打字的地方，一段就夠，後面
/// 還有就單排一個 `…`，全文是 `空格 k` 的事——說明一長，浮窗就蓋住了正在寫的代碼。
///
/// 服務器把簽名與說明排在一起：rust-analyzer 的 hover 是「一對圍欄 ＋ `---`
/// ＋ 正文」。所以跳過圍欄裏的東西與分隔線，第一行真正的散文起算一段。
///
/// `None` ＝整段没有一句散文（只有簽名）——那就什麼都不畫，寧可不說。
pub fn first_paragraph(told: &str) -> Option<String> {
    let mut fenced = false;
    let mut said: Vec<&str> = Vec::new();
    let mut more = false;
    for line in told.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            // 圍欄開著的時候碰到第二道就是關；收過一段之後碰到圍欄就是「後面還有」。
            if !said.is_empty() {
                more = true;
                break;
            }
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // **那一對圍欄這一路上早被拆過了**。
        //
        // Warning: 這一支收的是 [`Told::text`]，而 `Told` 裏那段字已經過了
        // [`inline`]——圍欄一行不剩，裏面那幾行各自裹上了一對反引號。上面那道
        // 跳圍欄的閘碰不到它們；不另外跳，`println!` 的 hover 交出來的就是
        // `` `std::macros` `` 而不是「Prints to the standard output」。整行就是一段行內代碼的，在散文
        // 開始之前一律當簽名跳掉；反引號只有首尾那兩個纔算，不然「`甲` 和 `乙`」
        // 這種真散文也會被當成簽名。
        let only_code = trimmed.len() >= 2
            && trimmed.starts_with('`')
            && trimmed.ends_with('`')
            && trimmed.matches('`').count() == 2;
        if said.is_empty() && only_code {
            continue;
        }
        // `---` 是 rust-analyzer 拿來隔開簽名與說明的，不是正文。
        if trimmed.chars().all(|c| c == '-') && trimmed.len() >= 3 {
            continue;
        }
        if trimmed.is_empty() {
            if said.is_empty() {
                continue;
            }
            // 一段完了。後面還有没有字，決定要不要那一個 `…`。
            more = told
                .lines()
                .skip_while(|l| !std::ptr::eq(l.as_ptr(), line.as_ptr()))
                .skip(1)
                .any(|l| !l.trim().is_empty());
            break;
        }
        said.push(trimmed);
    }
    if said.is_empty() {
        return None;
    }
    let mut out = said.join("\n");
    if more {
        out.push_str("\n…");
    }
    Some(out)
}

fn without_the_holes(snippet: &str) -> String {
    let mut out = String::new();
    let mut chars = snippet.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // 轉義：下一個字原樣留着。
            '\\' => match chars.next() {
                Some(next) => out.push(next),
                None => out.push('\\'),
            },
            '$' => match chars.peek() {
                // `${…}`：數字之後要麼就完了，要麼 `:默認`，要麼 `|甲,乙|`。
                Some('{') => {
                    chars.next();
                    let mut body = String::new();
                    let mut depth = 1usize;
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                if let Some(next) = chars.next() {
                                    body.push(next);
                                }
                            }
                            '{' => {
                                depth += 1;
                                body.push(c);
                            }
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                                body.push(c);
                            }
                            _ => body.push(c),
                        }
                    }
                    // `1:默認` 的默認那一半；没有冒號就整個是個序號，没有字。
                    match body.split_once(':') {
                        Some((_, text)) => out.push_str(&without_the_holes(text)),
                        None => {
                            if let Some((_, choices)) = body.split_once('|') {
                                out.push_str(
                                    choices
                                        .trim_end_matches('|')
                                        .split(',')
                                        .next()
                                        .unwrap_or(""),
                                );
                            }
                        }
                    }
                }
                // `$1`、`$0`：一串數字，去掉。`$` 後面不是數字也不是 `{` 的話，
                // 那個 `$` 就是個普通的錢號（服務器本該轉義，没轉義就按字面算）。
                Some(c) if c.is_ascii_digit() => {
                    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        chars.next();
                    }
                }
                _ => out.push('$'),
            },
            _ => out.push(c),
        }
    }
    out
}

/// **The server's list, narrowed by the half word already typed.** Items
/// with the typed word as an exact prefix go first; fuzzy matches go below.
///
/// **Why the server does not do it.** A list with `isIncomplete: false` means
/// 「this is all of it; filter it yourself as they type」: rust-analyzer gives
/// every item that can follow the point (131 after `.unwrap`'s `.`), in its own
/// order, and does not hear about the letters typed after. VS Code and helix
/// filter on their side.
///
/// **Narrowed, not only re-ranked.** An item that does not hold the typed
/// letters in order leaves the list, as in helix (whose matcher only keeps
/// what matches), so the list shrinks as the word grows. It matches
/// [`Offer::filter_text`], not the label, because the server filters by
/// `filterText`: what is dropped is what the server would drop too.
///
/// Four tiers, each **in the server's own order** (its relevance, which knows
/// the language better than this end does):
///
/// | Tier | What |
/// | --- | --- |
/// | 0 | the word itself |
/// | 1 | starts with it, case and all |
/// | 2 | starts with it, case aside |
/// | 3 | holds its letters in order (fuzzy) |
///
/// An empty word (just after `.` or `::`) keeps the server's list as it came.
pub fn narrow(items: &[Offer], word: &str) -> Vec<Offer> {
    if word.is_empty() {
        return items.to_vec();
    }
    let small = word.to_lowercase();
    let tier = |offer: &Offer| -> Option<u8> {
        let text = offer.filter_text();
        if text == word {
            return Some(0);
        }
        if text.starts_with(word) {
            return Some(1);
        }
        let quiet = text.to_lowercase();
        if quiet.starts_with(&small) {
            return Some(2);
        }
        // The letters in order, anywhere: `unwrap` matches `unwrap_or_default`
        // and `u_n_w…` alike. Not scored: this tier comes last anyway.
        let mut want = small.chars().peekable();
        for c in quiet.chars() {
            if want.peek() == Some(&c) {
                want.next();
            }
        }
        want.peek().is_none().then_some(3)
    };
    let mut kept: Vec<(u8, &Offer)> = items
        .iter()
        .filter_map(|o| tier(o).map(|t| (t, o)))
        .collect();
    // A stable sort: within a tier the server's order stays.
    kept.sort_by_key(|(t, _)| *t);
    kept.into_iter().map(|(_, o)| o.clone()).collect()
}

/// Read a `SignatureHelp` answer. See [`SignatureHelp`].
///
/// Warning: **`activeParameter` 說的是第幾個參數，不是第幾格字。** 哪一段要加重得自己
/// 去 `parameters` 那張表上取：那裏的 `label` 可以是一個字串（在簽名裏找它），也可以
/// 是一對 UTF-16 下標。兩種都認——rust-analyzer 給下標，pylsp 與 tinymist 給字串。
///
/// Warning: **參數那一層也有自己的 `activeParameter`**（協議 3.16 起）：簽名自己說的
/// 蓋過頂上那一個，寫成 `null` 就是「這一個没有」。頂上那個是每一個重載的默認
/// ——clangd 只說頂上那一個。
///
/// `signatures: []` 與 `null` 是同一句話：没有簽名（mojo 就回前一種）。
fn signature(result: Option<&serde_json::Value>) -> Option<SignatureHelp> {
    let result = result?;
    let top = result
        .get("activeParameter")
        .and_then(|n| n.as_u64())
        .map(|n| n as usize);
    let all: Vec<Signature> = result
        .get("signatures")?
        .as_array()?
        .iter()
        .filter_map(|one| one_signature(one, top))
        .collect();
    if all.is_empty() {
        return None;
    }
    let active = result
        .get("activeSignature")
        .and_then(|n| n.as_u64())
        .map(|n| n as usize);
    Some(SignatureHelp { all, active })
}

/// One `SignatureInformation`, with `top` the answer's own
/// `activeParameter`.
fn one_signature(one: &serde_json::Value, top: Option<usize>) -> Option<Signature> {
    let label = one.get("label")?.as_str()?.to_string();
    let nth = match one.get("activeParameter") {
        Some(serde_json::Value::Null) => None,
        Some(n) => n.as_u64().map(|n| n as usize),
        None => top,
    };
    let parameters: &[serde_json::Value] = one
        .get("parameters")
        .and_then(|p| p.as_array())
        .map_or(&[], Vec::as_slice);
    let active = nth.and_then(|nth| {
        parameter_spans(&label, parameters)
            .get(nth)
            .copied()
            .flatten()
    });
    let param_doc = nth
        .and_then(|nth| parameters.get(nth))
        .and_then(|p| doc_of(p.get("documentation")));
    Some(Signature {
        label,
        active,
        doc: doc_of(one.get("documentation")),
        param_doc,
    })
}

/// **Where each parameter stands in `label`**, in characters; `None` for one
/// that cannot be found there.
///
/// Warning: **A name is looked for from the opening bracket, each past the
/// one before it**, as Neovim does: looked for from the start, the `e` of
/// `def f(self, e)` is found inside `def`, and a name that is also the
/// function's would be found in the function's name. Not found is not
/// guessed: rather nothing in gold than the wrong part.
fn parameter_spans(label: &str, parameters: &[serde_json::Value]) -> Vec<Option<(usize, usize)>> {
    let units = label.encode_utf16().count();
    // The byte the next name is looked for from.
    let mut from = label.find('(').map_or(0, |at| at + 1);
    let mut spans = Vec::with_capacity(parameters.len());
    for parameter in parameters {
        let span = match parameter.get("label") {
            // 一對 UTF-16 下標，直接是簽名裏的那一段。服務器數的是 UTF-16 碼元，
            // 這一頭數字符。
            Some(serde_json::Value::Array(pair)) => {
                let at = |n: usize| {
                    pair.get(n)
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize)
                        .filter(|&v| v <= units)
                };
                match (
                    at(0).map(|a| crate::problem::char_column(label, a)),
                    at(1).map(|b| crate::problem::char_column(label, b)),
                ) {
                    (Some(a), Some(b)) if a < b => {
                        from = from.max(
                            label
                                .char_indices()
                                .nth(b)
                                .map_or(label.len(), |(byte, _)| byte),
                        );
                        Some((a, b))
                    }
                    _ => None,
                }
            }
            // **As a whole word where it is one**: `a` in `clamp(value: float,
            // a: float)` is the parameter, not the letter in `float`. A name
            // found nowhere as a word is taken where it first stands.
            Some(serde_json::Value::String(name)) if !name.is_empty() => label
                .get(from..)
                .and_then(|rest| {
                    let wordy = |c: char| c.is_alphanumeric() || c == '_';
                    rest.match_indices(name.as_str())
                        .map(|(at, _)| at)
                        .find(|&at| {
                            !rest[..at].chars().next_back().is_some_and(wordy)
                                && !rest[at + name.len()..].chars().next().is_some_and(wordy)
                        })
                        .or_else(|| rest.find(name.as_str()))
                })
                .map(|at| {
                    let at = from + at;
                    from = at + name.len();
                    let a = label[..at].chars().count();
                    (a, a + name.chars().count())
                }),
            _ => None,
        };
        spans.push(span);
    }
    spans
}

/// A `documentation`: a bare string is plain text, a `MarkupContent` says
/// which it is. Nothing for an empty one.
fn doc_of(value: Option<&serde_json::Value>) -> Option<Doc> {
    let (text, markdown) = match value? {
        serde_json::Value::String(text) => (text.clone(), false),
        content => (
            content.get("value")?.as_str()?.to_string(),
            content.get("kind").and_then(|k| k.as_str()) == Some("markdown"),
        ),
    };
    (!text.trim().is_empty()).then_some(Doc { text, markdown })
}

/// The answer that says nothing to a request: `null`, except for
/// `workspace/configuration`, which is answered item for item (a bare
/// `null` breaks the spec, and the factory starts servers that ask). Each item is read from the server's `config` when it
/// has one (see [`read_with`]).
///
/// Warning: **An empty `section` is the whole table**, as one with none:
/// `vscode-eslint-language-server` sends `""` (helix's note on it).
fn nothing_for(
    method: &str,
    value: &serde_json::Value,
    settings: Option<&serde_json::Value>,
) -> String {
    match method {
        "workspace/configuration" => {
            let items = value
                .pointer("/params/items")
                .and_then(|i| i.as_array())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let one = |item: &serde_json::Value| -> serde_json::Value {
                let mut here = settings;
                if let Some(section) = item
                    .get("section")
                    .and_then(|s| s.as_str())
                    .filter(|s| !s.is_empty())
                {
                    for part in section.split('.') {
                        here = here.and_then(|h| h.get(part));
                    }
                }
                here.cloned().unwrap_or(serde_json::Value::Null)
            };
            serde_json::Value::Array(items.iter().map(one).collect()).to_string()
        }
        _ => "null".to_string(),
    }
}

/// The answer to a request we do not really implement.
///
/// `id` 是**那條請求裏的 JSON 原樣**（`4` 或 `"abc"`），所以回去的號碼和來的那個
/// 逐字節相同——協議要的就是這個。
pub fn answer_with(id: &str, result: &str) -> String {
    format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#)
}

/// Turn a `publishDiagnostics` notification into problems.
fn said(value: &serde_json::Value) -> Notice {
    let params = value.get("params");
    let Some(uri) = params.and_then(|p| p.get("uri")).and_then(|u| u.as_str()) else {
        return Notice::Nothing;
    };
    let Some(path) = path_of(uri) else {
        return Notice::Nothing;
    };
    let list = params
        .and_then(|p| p.get("diagnostics"))
        .and_then(|d| d.as_array());
    let said = list
        .map(|list| list.iter().filter_map(one).collect())
        .unwrap_or_default();
    let raw = list
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let line = |end: &str| {
                entry
                    .pointer(&format!("/range/{end}/line"))?
                    .as_u64()
                    .map(|n| n as usize)
            };
            Some((line("start")?, line("end")?, entry.to_string()))
        })
        .collect();
    Notice::Said { path, said, raw }
}

/// One entry of the `diagnostics` array.
fn one(entry: &serde_json::Value) -> Option<Problem> {
    let start = entry.get("range")?.get("start")?;
    let message = entry.get("message")?.as_str()?.trim().to_string();
    // Warning: **A missing severity is not a hint, it is an error.** The
    // specification says so (「If omitted it is up to the client to interpret
    // ... as error」), and guessing the other way hides the one kind of
    // complaint a person must see.
    let severity = match entry.get("severity").and_then(|s| s.as_i64()) {
        Some(n) => Severity::from_lsp(n),
        None => Severity::Error,
    };
    Some(Problem {
        line: start.get("line")?.as_u64()? as usize,
        utf16_column: start.get("character").and_then(|c| c.as_u64()).unwrap_or(0) as usize,
        severity,
        message,
        source: entry
            .get("source")
            .and_then(|s| s.as_str())
            .map(str::to_string),
        // A number or a string, the specification says.
        code: match entry.get("code") {
            Some(serde_json::Value::String(text)) => Some(text.clone()),
            Some(serde_json::Value::Number(n)) => Some(n.to_string()),
            _ => None,
        },
    })
}

// ---- URIs -----------------------------------------------------------------

/// `file:///…` for a path.
///
/// Warning: **Only the characters a URI may carry go through unescaped.** A path
/// with a space or a 漢字 in it — and every manuscript in this editor's own
/// tests has 漢字 in it — is rejected by a strict server, and the symptom is a
/// file that simply never gets any diagnostics.
pub fn uri_of(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::from("file://");
    // Windows paths do not start with a separator; the URI must.
    if !text.starts_with('/') {
        out.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            // A Windows drive letter's colon is left alone; so is nothing else.
            b':' => out.push(':'),
            b'\\' => out.push('/'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The path a `file://` URI names, undoing the escaping above.
pub fn path_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // `file:///path` on unix, `file:///C:/path` on Windows — the authority is
    // empty either way, so what is left starts at the first `/`.
    let rest = rest
        .strip_prefix('/')
        .map(|r| format!("/{r}"))
        .unwrap_or_else(|| rest.to_string());
    let mut bytes = Vec::new();
    let mut chars = rest.bytes();
    while let Some(byte) = chars.next() {
        match byte {
            b'%' => {
                let hex: Vec<u8> = chars.by_ref().take(2).collect();
                let hex = std::str::from_utf8(&hex).ok()?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
            }
            other => bytes.push(other),
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    // `/C:/x` is a Windows path wearing a URI's leading slash.
    #[cfg(windows)]
    let text = match text.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => text[1..].to_string(),
        _ => text,
    };
    Some(PathBuf::from(text))
}

/// A string, as JSON writes one.
///
/// Hand-written rather than `serde_json::to_string`, because every call here
/// is building one field of a message whose shape is a literal — and a literal
/// is the clearest possible statement of what goes on the wire. The preview
/// and the link graph's page write their strings by it too.
pub(crate) fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            // Warning: The control characters must be escaped or the JSON is
            // invalid — and a file with a stray `\u{1}` in it is a file the
            // server then never hears about.
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    /// `documentSymbol` answers come as a tree or a flat list, and
    /// `workspace/symbol` answers flat with their files: all
    /// flattened, a child's container its parent's name, kinds as helix
    /// names them.
    #[test]
    fn symbols_are_read_from_trees_and_from_lists() {
        let tree = r#"{"jsonrpc":"2.0","id":4,"result":[{"name":"Beta","kind":19,"range":{"start":{"line":3,"character":0},"end":{"line":3,"character":30}},"selectionRange":{"start":{"line":3,"character":5},"end":{"line":3,"character":9}},"children":[{"name":"gamma","kind":6,"range":{"start":{"line":3,"character":12},"end":{"line":3,"character":28}},"selectionRange":{"start":{"line":3,"character":15},"end":{"line":3,"character":20}}}]}]}"#;
        let Notice::Answer { symbols, .. } = read(tree, 1) else {
            panic!()
        };
        let got: Vec<(&str, &str, Option<&str>, usize, usize)> = symbols
            .iter()
            .map(|s| {
                (
                    s.kind,
                    s.name.as_str(),
                    s.container.as_deref(),
                    s.line,
                    s.utf16_column,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("object", "Beta", None, 3, 5),
                ("method", "gamma", Some("Beta"), 3, 15)
            ]
        );

        let list = r#"{"jsonrpc":"2.0","id":5,"result":[{"name":"gamma","kind":12,"containerName":"Beta","location":{"uri":"file:///p/b.rs","range":{"start":{"line":3,"character":15},"end":{"line":3,"character":20}}}}]}"#;
        let Notice::Answer { symbols, .. } = read(list, 1) else {
            panic!()
        };
        assert_eq!(symbols[0].kind, "function");
        assert_eq!(symbols[0].container.as_deref(), Some("Beta"));
        assert_eq!(symbols[0].path.as_deref(), Some(Path::new("/p/b.rs")));
        assert_eq!((symbols[0].line, symbols[0].utf16_column), (3, 15));
    }

    /// A diagnostic's code is kept, a number or a string.
    #[test]
    fn a_diagnostics_code_is_kept() {
        let message = r#"{"method":"textDocument/publishDiagnostics","params":{"uri":"file:///a","diagnostics":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"message":"m","code":"E0308"},{"range":{"start":{"line":1,"character":0},"end":{"line":1,"character":1}},"message":"n","code":7}]}}"#;
        let Notice::Said { said, .. } = read(message, 1) else {
            panic!()
        };
        let codes: Vec<Option<&str>> = said.iter().map(|p| p.code.as_deref()).collect();
        assert_eq!(codes, [Some("E0308"), Some("7")]);
    }

    use super::*;

    #[test]
    fn a_message_is_framed_by_its_length_in_bytes() {
        let body = r#"{"a":"漢"}"#;
        let framed = frame(body);
        let text = String::from_utf8(framed.clone()).unwrap();
        assert!(text.starts_with(&format!("Content-Length: {}\r\n\r\n", body.len())));
        // Warning: 位元組，不是字：那個漢字佔三個。
        assert_eq!(body.len(), 11, "three bytes for 漢");
        // …and it reads back whole.
        let mut buf = framed;
        assert_eq!(take_frame(&mut buf).as_deref(), Some(body));
        assert!(buf.is_empty());
    }

    #[test]
    fn half_a_message_is_not_an_error_it_is_not_yet() {
        let body = r#"{"jsonrpc":"2.0"}"#;
        let whole = frame(body);
        let mut buf = whole[..whole.len() - 4].to_vec();
        assert_eq!(take_frame(&mut buf), None, "還没到齊");
        buf.extend_from_slice(&whole[whole.len() - 4..]);
        assert_eq!(
            take_frame(&mut buf).as_deref(),
            Some(body),
            "到齊了就讀得出"
        );
    }

    /// Warning: `Content-Type` is in the specification. A reader that assumed the
    /// length came first would lose step here and never find it again.
    #[test]
    fn another_header_is_stepped_over() {
        let mut buf = b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: 2\r\n\r\n{}".to_vec();
        assert_eq!(take_frame(&mut buf).as_deref(), Some("{}"));
    }

    #[test]
    fn two_messages_in_one_read_come_out_one_at_a_time() {
        let mut buf = frame("{\"a\":1}");
        buf.extend(frame("{\"b\":2}"));
        assert_eq!(take_frame(&mut buf).as_deref(), Some("{\"a\":1}"));
        assert_eq!(take_frame(&mut buf).as_deref(), Some("{\"b\":2}"));
        assert_eq!(take_frame(&mut buf), None);
    }

    #[test]
    fn a_published_list_becomes_problems() {
        let message = r#"{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{
            "uri":"file:///tmp/a.rs","diagnostics":[
              {"range":{"start":{"line":3,"character":8},"end":{"line":3,"character":9}},
               "severity":1,"source":"rustc","message":"cannot find value `x`"},
              {"range":{"start":{"line":9,"character":0},"end":{"line":9,"character":4}},
               "severity":2,"message":"unused"}
            ]}}"#;
        let Notice::Said { path, said, .. } = read(message, 1) else {
            panic!("a publish is a publish");
        };
        assert_eq!(path, PathBuf::from("/tmp/a.rs"));
        assert_eq!(said.len(), 2);
        assert_eq!(said[0].line, 3);
        assert_eq!(said[0].utf16_column, 8);
        assert_eq!(said[0].severity, Severity::Error);
        assert_eq!(said[0].source.as_deref(), Some("rustc"));
        assert_eq!(said[1].severity, Severity::Warn);
    }

    /// Warning: **No severity means an error**, which is what the specification
    /// says. Reading it as the quietest kind would hide the loudest one.
    #[test]
    fn a_complaint_with_no_severity_is_an_error() {
        let message = r#"{"method":"textDocument/publishDiagnostics","params":{"uri":"file:///a",
            "diagnostics":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"message":"?"}]}}"#;
        let Notice::Said { said, .. } = read(message, 1) else {
            panic!()
        };
        assert_eq!(said[0].severity, Severity::Error);
    }

    #[test]
    fn an_empty_list_is_a_file_with_nothing_wrong_not_a_message_to_drop() {
        let message = r#"{"method":"textDocument/publishDiagnostics","params":{"uri":"file:///a","diagnostics":[]}}"#;
        assert_eq!(
            read(message, 1),
            Notice::Said {
                path: PathBuf::from("/a"),
                said: Vec::new(),
                raw: Vec::new()
            }
        );
    }

    #[test]
    fn the_answer_to_initialize_is_the_handshake_and_a_server_request_is_not() {
        assert_eq!(
            read(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#, 1),
            Notice::Ready {
                signature_triggers: Vec::new(),
                name: None,
                version: None
            }
        );
        assert_eq!(
            read(
                r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"signatureHelpProvider":{"triggerCharacters":["(",",","<"]}}}}"#,
                1
            ),
            Notice::Ready {
                signature_triggers: vec!["(".into(), ",".into(), "<".into()],
                name: None,
                version: None
            },
            "the server's own trigger characters",
        );
        // What it says it is (tinymist 0.15.12's own words).
        assert_eq!(
            read(
                r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{},"serverInfo":{"name":"tinymist","version":"0.15.12"}}}"#,
                1
            ),
            Notice::Ready {
                signature_triggers: Vec::new(),
                name: Some("tinymist".into()),
                version: Some("0.15.12".into())
            }
        );
        // Warning: **Every other answer comes back with its id** (#53 ②), because
        // only the front end knows which id it sent for what (`gd` waits on one).
        assert_eq!(
            read(r#"{"jsonrpc":"2.0","id":7,"result":{}}"#, 1),
            Notice::Answer {
                id: 7,
                places: Vec::new(),
                told: None,
                offers: Vec::new(),
                incomplete: false,
                signature: None,
                edits: Vec::new(),
                actions: Vec::new(),
                symbols: Vec::new(),
                spans: Vec::new(),
                error: None,
                executed: None,
            }
        );
        // A formatting answer is a `TextEdit[]`, with no file named (`=`).
        let Notice::Answer { edits, spans, .. } = read(
            r#"{"jsonrpc":"2.0","id":9,"result":[{"range":{"start":{"line":0,"character":2},"end":{"line":0,"character":4}},"newText":" "}]}"#,
            1,
        ) else {
            panic!("an answer")
        };
        assert_eq!(edits.len(), 1);
        assert_eq!(
            (edits[0].from, edits[0].to, edits[0].text.as_str()),
            ((0, 2), (0, 4), " ")
        );
        assert!(spans.is_empty(), "an edit is not a highlight");
        // A `DocumentHighlight[]` is ranges with no file named (Space h).
        let Notice::Answer { spans, places, .. } = read(
            r#"{"jsonrpc":"2.0","id":8,"result":[{"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":7}},"kind":1}]}"#,
            1,
        ) else {
            panic!("an answer")
        };
        assert_eq!(
            spans,
            [Span {
                from: (1, 4),
                to: (1, 7)
            }]
        );
        assert!(places.is_empty());
        // A *request* from the server has a method as well as an id, and must
        // be answered or the server may wait on it forever.
        assert_eq!(
            read(
                r#"{"jsonrpc":"2.0","id":2,"method":"client/registerCapability"}"#,
                1
            ),
            Notice::Asked {
                id: "2".into(),
                result: "null".into()
            }
        );
        // Warning: **號碼也可以是字串**（協議兩種都許）。讀成 `Nothing` 就没人答，
        // 而等自己註冊回音的服務器就停在那裏。回去的號碼要和來的那個逐字節相同，
        // 所以引號也帶着。
        assert_eq!(
            read(
                r#"{"jsonrpc":"2.0","id":"abc","method":"client/registerCapability"}"#,
                1
            ),
            Notice::Asked {
                id: "\"abc\"".into(),
                result: "null".into()
            }
        );
        assert_eq!(
            answer_with("\"abc\"", "null"),
            r#"{"jsonrpc":"2.0","id":"abc","result":null}"#
        );
        // Settings asked for come back as a list, one per item.
        assert_eq!(
            read(
                r#"{"jsonrpc":"2.0","id":7,"method":"workspace/configuration","params":{"items":[{"section":"a"},{"section":"b"}]}}"#,
                1
            ),
            Notice::Asked {
                id: "7".into(),
                result: "[null,null]".into()
            }
        );
        // A plain notification wants nothing back.
        assert_eq!(
            read(r#"{"jsonrpc":"2.0","method":"$/progress"}"#, 1),
            Notice::Nothing
        );
    }

    /// **A server's `config`** goes out three ways, as helix sends it
    /// `initializationOptions`, the push after `initialized`,
    /// and the answer to `workspace/configuration`.
    #[test]
    fn a_server_s_config_is_its_initialization_options_and_its_settings() {
        let config = serde_json::json!({ "provideFormatter": true, "json": { "validate": { "enable": true } } });
        let hello: serde_json::Value =
            serde_json::from_str(&initialize(1, Path::new("/tmp"), Some(&config)))
                .expect("valid JSON");
        assert_eq!(hello["params"]["initializationOptions"], config);
        assert_eq!(
            hello["params"]["capabilities"]["workspace"]["configuration"],
            true
        );
        let bare: serde_json::Value =
            serde_json::from_str(&initialize(1, Path::new("/tmp"), None)).expect("valid JSON");
        assert!(
            bare["params"].get("initializationOptions").is_none(),
            "no config, no key"
        );

        let push: serde_json::Value =
            serde_json::from_str(&did_change_configuration(&config)).expect("valid JSON");
        assert_eq!(push["method"], "workspace/didChangeConfiguration");
        assert_eq!(push["params"]["settings"], config);

        // Each item gets the part its section names; a dotted section walks
        // in, an empty one is the whole table, and a missing part is `null`.
        let asked = r#"{"jsonrpc":"2.0","id":7,"method":"workspace/configuration","params":{"items":[{"section":"json"},{"section":"json.validate.enable"},{"section":""},{},{"section":"css"}]}}"#;
        let Notice::Asked { id, result } = read_with(asked, 1, Some(&config)) else {
            panic!("a request")
        };
        assert_eq!(id, "7");
        let result: serde_json::Value = serde_json::from_str(&result).expect("valid JSON");
        assert_eq!(
            result,
            serde_json::json!([{ "validate": { "enable": true } }, true, config, config, null])
        );
        // Without a config it is still one `null` per item.
        assert_eq!(
            read_with(asked, 1, None),
            Notice::Asked {
                id: "7".into(),
                result: "[null,null,null,null,null]".into()
            }
        );
    }

    #[test]
    fn nonsense_from_a_server_is_not_a_crash() {
        assert_eq!(read("not json at all", 1), Notice::Nothing);
        assert_eq!(read("", 1), Notice::Nothing);
        assert_eq!(read("[]", 1), Notice::Nothing);
    }

    /// **三種回答都合法，而服務器真的不一樣**（#53 ②）。
    ///
    /// 規範允許一個 `Location`、一串 `Location`、或者一串 `LocationLink`（它把
    /// 範圍叫 `targetSelectionRange`）。`rust-analyzer` 送的是第三種——只認一
    /// 種，能用到換服務器那天爲止。
    #[test]
    fn a_definition_answers_in_three_shapes_and_all_of_them_are_read() {
        let here = |m: &str| match read(m, 1) {
            Notice::Answer { places, .. } => places,
            other => panic!("是一條回答：{other:?}"),
        };
        let want = Place {
            path: PathBuf::from("/a.rs"),
            line: 3,
            utf16_column: 7,
        };

        // 一個 Location。
        let one = r#"{"id":2,"result":{"uri":"file:///a.rs","range":{"start":{"line":3,"character":7},"end":{"line":3,"character":9}}}}"#;
        assert_eq!(here(one), std::slice::from_ref(&want));

        // 一串 Location。
        let many = r#"{"id":2,"result":[{"uri":"file:///a.rs","range":{"start":{"line":3,"character":7},"end":{"line":3,"character":9}}}]}"#;
        assert_eq!(here(many), std::slice::from_ref(&want));

        // 一串 LocationLink——rust-analyzer 送的這一種。
        let links = r#"{"id":2,"result":[{"targetUri":"file:///a.rs","targetRange":{"start":{"line":1,"character":0},"end":{"line":9,"character":1}},"targetSelectionRange":{"start":{"line":3,"character":7},"end":{"line":3,"character":9}}}]}"#;
        assert_eq!(
            here(links),
            [want],
            "Warning: 取的是 targetSelectionRange，不是整段"
        );

        // 說不出來的時候是 `null`，不是錯。
        assert_eq!(here(r#"{"id":2,"result":null}"#), []);
        assert_eq!(here(r#"{"id":2,"result":[]}"#), []);
    }

    /// **hover 的三種回答，以及 Markdown 是怎麽留下來的**（#53 ③）。
    ///
    /// `contents` 可以是 `MarkupContent`、一個裸字串、`{language, value}`，
    /// 或者它們的一串。圍欄變成**行內代碼**——浮窗畫的是行內標記，而簽名是整條
    /// 回答裏最有用的一行，要留住它的墨色。
    #[test]
    fn a_hover_answers_in_several_shapes_and_stays_markdown() {
        let told_of = |m: &str| match read(m, 1) {
            Notice::Answer { told, .. } => told,
            other => panic!("是一條回答：{other:?}"),
        };
        let said = |m: &str| told_of(m).map(|t| t.text);

        // rust-analyzer 送的這一種：MarkupContent，裏面是 Markdown。
        let ra = r#"{"id":3,"result":{"contents":{"kind":"markdown","value":"```rust\nfn counted(text: &str) -> usize\n```\n\n---\n\n**數**一數有幾個字。"}}}"#;
        assert_eq!(
            said(ra).as_deref(),
            Some("`fn counted(text: &str) -> usize`\n\n**數**一數有幾個字。"),
            "Warning: 圍欄變行內代碼，`---` 變一個空行，`**粗**` 原樣留着讓編輯器自己畫"
        );

        // 裸字串，以及舊的 {language, value}。
        assert_eq!(
            said(r#"{"id":3,"result":{"contents":"一句話"}}"#).as_deref(),
            Some("一句話")
        );
        // 舊的那一種是一段代碼，所以照它說的語言當一道圍欄收：行內代碼，帶顏色。
        assert_eq!(
            said(r#"{"id":3,"result":{"contents":{"language":"rust","value":"usize"}}}"#)
                .as_deref(),
            Some("`usize`")
        );

        // 一串。
        assert_eq!(
            said(r#"{"id":3,"result":{"contents":["甲","乙"]}}"#).as_deref(),
            Some("甲\n\n乙")
        );

        // 無話可說是 `null`，不是錯——空的也算無話可說。
        assert_eq!(said(r#"{"id":3,"result":null}"#), None);
        assert_eq!(
            said(r#"{"id":3,"result":{"contents":{"kind":"markdown","value":""}}}"#),
            None
        );

        // Warning: **問定義的答案不會被讀成 hover，反過來也一樣。**
        let where_ = r#"{"id":2,"result":{"uri":"file:///a.rs","range":{"start":{"line":3,"character":7},"end":{"line":3,"character":9}}}}"#;
        assert_eq!(said(where_), None, "定義的答案裏没有 contents");
        match read(ra, 1) {
            Notice::Answer { places, .. } => assert!(places.is_empty(), "hover 裏没有地方"),
            other => panic!("{other:?}"),
        }
    }

    /// **`kind` 說純文本，就不能拿 Markdown 的墨去畫**（Python 的 docstring
    /// 裏 `Main API` 底下那一行 `======` 不許當成標題記號）。
    ///
    /// 兩件事：`Told::markdown` 要跟着服務器說的走，而純文本**不許過
    /// [`inline`]**——它會把一行三個減號吃掉，把 ASCII 畫的表格每一行包進反
    /// 引號。
    #[test]
    fn a_plaintext_answer_is_not_read_as_markdown() {
        let told_of = |m: &str| match read(m, 1) {
            Notice::Answer { told, .. } => told,
            other => panic!("是一條回答：{other:?}"),
        };

        // pylsp 在 `contentFormat` 把 plaintext 排在前頭時送的就是這一種：
        // 生的 reStructuredText docstring。
        let plain = r#"{"id":3,"result":{"contents":{"kind":"plaintext","value":"Main API\n========\nrun(...): 跑一條命令\n\n---\n\n末尾"}}}"#;
        let told = told_of(plain).expect("有東西");
        assert!(!told.markdown, "服務器說了是純文本");
        assert_eq!(
            told.text, "Main API\n========\nrun(...): 跑一條命令\n\n---\n\n末尾",
            "Warning: 一個字都不許改——`---` 還在，換行還在"
        );

        // 同一段話，`kind` 換成 markdown，就照 Markdown 收拾。
        let marked = plain.replace("plaintext", "markdown");
        let told = told_of(&marked).expect("有東西");
        assert!(told.markdown);
        assert!(
            !told.text.contains("---"),
            "`---` 變成了一個空行：{}",
            told.text
        );

        // 没有 `kind` 的那幾種舊形狀一律算 Markdown。
        for shape in [
            r#"{"id":3,"result":{"contents":"一句話"}}"#,
            r#"{"id":3,"result":{"contents":{"language":"rust","value":"usize"}}}"#,
            r#"{"id":3,"result":{"contents":["甲","乙"]}}"#,
        ] {
            assert!(told_of(shape).expect(shape).markdown, "{shape}");
        }

        // 一串裏只要有一段是 Markdown，整條就按 Markdown 畫——混着的時候，
        // 少畫一段標記比把純文本畫錯更輕。
        let mixed = r#"{"id":3,"result":{"contents":[{"kind":"plaintext","value":"甲"},{"kind":"markdown","value":"**乙**"}]}}"#;
        assert!(told_of(mixed).expect("有東西").markdown);
        let all_plain = r#"{"id":3,"result":{"contents":[{"kind":"plaintext","value":"甲"},{"kind":"plaintext","value":"乙"}]}}"#;
        assert!(!told_of(all_plain).expect("有東西").markdown);
    }

    /// The kind of each run of a code line, with its characters.
    fn kinds(told: &Told, line: usize) -> Vec<(crate::markdown::Kind, String)> {
        let text: Vec<char> = told.text.lines().nth(line).unwrap_or("").chars().collect();
        let code = told
            .code
            .iter()
            .find(|c| c.line == line)
            .expect("the line is coloured");
        code.spans
            .iter()
            .map(|s| (s.kind, text[s.start..s.end].iter().collect()))
            .collect()
    }

    fn says(
        kinds: &[(crate::markdown::Kind, String)],
        token: crate::code::Token,
        word: &str,
    ) -> bool {
        kinds
            .iter()
            .any(|(k, w)| *k == crate::markdown::Kind::Token(token) && w == word)
    }

    fn markdown_hover(value: &str) -> Told {
        let message = serde_json::json!({"id": 3, "result": {"contents": {"kind": "markdown", "value": value}}});
        match read(&message.to_string(), 1) {
            Notice::Answer {
                told: Some(told), ..
            } => told,
            other => panic!("an answer: {other:?}"),
        }
    }

    /// **A fence's code is coloured by the grammar its tag names**, for every
    /// language with a grammar — the line keeps its backticks, and the runs
    /// fall on the code between them.
    #[test]
    fn a_hover_s_code_is_coloured_by_the_language_its_fence_names() {
        use crate::code::Token;
        let cases: &[(&str, &str, Token, &str)] = &[
            (
                "rust",
                "pub fn tally(words: &[String]) -> usize",
                Token::Keyword,
                "fn",
            ),
            (
                "rs",
                "pub fn tally(words: &[String]) -> usize",
                Token::Function,
                "tally",
            ),
            (
                "python",
                "def tally(words: list[str]) -> int",
                Token::Keyword,
                "def",
            ),
            (
                "py",
                "(function) def tally(words: list[str]) -> int",
                Token::Keyword,
                "def",
            ),
            (
                "mojo",
                "(function) def tally(words: List[String], limit: Int = Int(8)) raises -> Int",
                Token::Keyword,
                "raises",
            ),
            (
                "mojo",
                "(function) def tally(words: List[String], limit: Int = Int(8)) raises -> Int",
                Token::Function,
                "tally",
            ),
            (
                "typescript",
                "function tally(words: string[]): number",
                Token::Keyword,
                "function",
            ),
            (
                "ts",
                "(method) Array<number>.push(...items: number[]): number",
                Token::Function,
                "push",
            ),
            (
                "go",
                "func Tally(words []string) (n int, err error)",
                Token::Keyword,
                "func",
            ),
            (
                "c",
                "int tally(const char *words, size_t n)",
                Token::Keyword,
                "const",
            ),
            (
                "cpp",
                "int tally(const char *words, size_t n)",
                Token::Function,
                "tally",
            ),
            ("bash", "tally() { echo \"$1\"; }", Token::Function, "echo"),
            ("json", "{\"limit\": 8}", Token::Number, "8"),
            ("toml", "limit = 8", Token::Number, "8"),
        ];
        for &(tag, line, token, word) in cases {
            let told = markdown_hover(&format!("```{tag}\n{line}\n```\n---\nCounts the words."));
            assert_eq!(told.text, format!("`{line}`\n\nCounts the words."), "{tag}");
            let code = &told.code[0];
            assert_eq!(
                (code.line, code.from, code.to),
                (0, 1, 1 + line.chars().count()),
                "{tag}"
            );
            let kinds = kinds(&told, 0);
            assert!(
                says(&kinds, token, word),
                "{tag}: `{word}` is {token:?} in {kinds:?}"
            );
            assert!(
                code.spans.iter().all(|s| s.start >= 1 && s.end <= code.to),
                "{tag}: inside the backticks"
            );
        }
    }

    /// **A fence that names no language is the page's**, and one that names a
    /// language with no grammar here is not coloured — it keeps the one ink of
    /// inline code.
    #[test]
    fn an_untagged_fence_takes_the_page_s_language_and_an_unknown_one_none() {
        use crate::code::{Language, Token};
        let told = markdown_hover("```\ndef tally(words) -> int\n```");
        assert!(told.code.is_empty(), "no page, no language");
        let told = told.coloured(Some(Language::Python));
        assert!(says(&kinds(&told, 0), Token::Keyword, "def"));

        let tagged =
            markdown_hover("```rust\nfn tally() -> usize\n```").coloured(Some(Language::Python));
        assert!(
            says(&kinds(&tagged, 0), Token::Keyword, "fn"),
            "the fence's own word wins over the page"
        );

        for tag in ["text", "plaintext", "klingon"] {
            let told = markdown_hover(&format!("```{tag}\nfn tally() -> usize\n```"))
                .coloured(Some(Language::Rust));
            assert!(told.code.is_empty(), "{tag}");
            assert_eq!(told.text, "`fn tally() -> usize`", "{tag}: drawn as before");
        }
    }

    /// **A block is parsed whole**: its lines land on the lines of the text
    /// they were written to, a blank line taking none, a line with a backtick
    /// in it bare, and two blocks each by its own grammar.
    #[test]
    fn a_hover_s_code_lines_land_where_they_are_written() {
        use crate::code::Token;
        let told = markdown_hover("```rust\nfn tally(\n\n    words: &[String],\n) -> usize\n```\n\nProse.\n\n```python\nprint(`x`)\n```");
        assert_eq!(
            told.text,
            "`fn tally(`\n\n`    words: &[String],`\n`) -> usize`\n\nProse.\n\nprint(`x`)"
        );
        let at: Vec<(usize, usize)> = told.code.iter().map(|c| (c.line, c.from)).collect();
        assert_eq!(at, vec![(0, 1), (2, 1), (3, 1), (7, 0)]);
        assert!(
            says(&kinds(&told, 3), Token::Type, "usize"),
            "{:?}",
            kinds(&told, 3)
        );
        assert!(
            says(&kinds(&told, 7), Token::BuiltinFunction, "print")
                || says(&kinds(&told, 7), Token::Function, "print"),
            "{:?}",
            kinds(&told, 7)
        );

        // The old `{language, value}` shape is a fence too.
        let message =
            r#"{"id":3,"result":{"contents":{"language":"python","value":"def tally() -> int"}}}"#;
        let Notice::Answer {
            told: Some(told), ..
        } = read(message, 1)
        else {
            panic!("an answer")
        };
        assert!(says(&kinds(&told, 0), Token::Keyword, "def"));
    }

    /// **A line break written as an entity is a line of the text**, and the
    /// code under it lands that much further down.
    #[test]
    fn an_entity_line_break_moves_the_code_under_it_down() {
        use crate::code::Token;
        let told = markdown_hover(
            "Says&#10;two\n```rust\nfn alpha_beta() -> u8\nfn b() -> u16\n```\nProse after.",
        );
        assert_eq!(
            told.text,
            "Says\ntwo\n`fn alpha_beta() -> u8`\n`fn b() -> u16`\nProse after."
        );
        let at: Vec<usize> = told.code.iter().map(|c| c.line).collect();
        assert_eq!(at, vec![2, 3]);
        assert!(
            says(&kinds(&told, 2), Token::Function, "alpha_beta"),
            "{:?}",
            kinds(&told, 2)
        );
        assert!(
            says(&kinds(&told, 3), Token::Type, "u16"),
            "{:?}",
            kinds(&told, 3)
        );
    }

    /// **The old `{language, value}` shape is fenced only when it holds no
    /// fence of its own**, and a part of an array that leaves a fence open is
    /// closed before the next.
    #[test]
    fn an_old_shape_with_its_own_fence_is_not_fenced_twice() {
        use crate::code::Token;
        let answer = |contents: serde_json::Value| {
            let message = serde_json::json!({"id": 3, "result": {"contents": contents}});
            match read(&message.to_string(), 1) {
                Notice::Answer {
                    told: Some(told), ..
                } => told,
                other => panic!("an answer: {other:?}"),
            }
        };
        let told = answer(serde_json::json!({"language": "rust", "value": "```\nfn a()\n```"}));
        assert_eq!(told.text, "`fn a()`");
        assert!(
            says(&kinds(&told, 0), Token::Keyword, "fn"),
            "the untagged inner fence takes the language"
        );
        let told = answer(
            serde_json::json!({"language": "rust", "value": "```python\ndef a(): pass\n```"}),
        );
        assert!(
            says(&kinds(&told, 0), Token::Keyword, "def"),
            "an inner fence's own name stands"
        );

        let told = answer(
            serde_json::json!(["```rust\nfn a()", {"language": "python", "value": "def b(): pass"}]),
        );
        assert_eq!(told.text, "`fn a()`\n\n`def b(): pass`");
        assert!(says(&kinds(&told, 0), Token::Keyword, "fn"));
        assert!(
            says(&kinds(&told, 2), Token::Keyword, "def"),
            "the open fence did not swallow the next part"
        );
    }

    /// **Colouring again for the page touches only the blocks that name no
    /// language**: the others keep what they were given.
    #[test]
    fn colouring_for_the_page_leaves_named_blocks_alone() {
        use crate::code::{Language, Token};
        let told = markdown_hover("```rust\nfn a() -> u8\n```\n\n```\ndef b(): pass\n```");
        let named = told.code.clone();
        assert_eq!(
            named.len(),
            1,
            "only the named block, before the page is known"
        );
        let told = told.coloured(Some(Language::Python));
        assert_eq!(told.code[0], named[0], "the named block as it was");
        assert!(says(&kinds(&told, 2), Token::Keyword, "def"));
    }

    /// 圍欄裏本來就有反引號的那一行不加引號——加了就把那一段提前關掉了。
    #[test]
    fn a_backtick_inside_a_fence_is_left_alone() {
        let raw = "```rust\nlet x = `y`;\nfn f()\n```";
        assert_eq!(inline(raw), "let x = `y`;\n`fn f()`");
    }

    /// **HTML 實體還原成字，空標題當空行**。
    ///
    /// 這一則是 `mojo-lsp-server` 對 `internal_representation` 真的答覆，一字未改。
    #[test]
    fn a_hover_does_not_show_the_server_s_html_entities() {
        let raw = "```mojo\n(function) def internal_representation(self) -> String\n```\n---\n\n###\nReturns the internal representation details as a String.\n\n#### Returns:\n&nbsp;&nbsp;A formatted string showing the number and its individual words.\n\n";
        let got = inline(raw);
        assert!(!got.contains("&nbsp;"), "實體不許畫成字面：\n{got}");
        assert!(
            got.contains("\u{a0}\u{a0}A formatted"),
            "還原成兩個不斷行空格：\n{got}"
        );
        assert!(
            !got.lines().any(|line| line.trim() == "###"),
            "空標題不佔一行：\n{got}"
        );
        assert!(got.contains("#### Returns:"), "有字的標題照舊：\n{got}");
        assert!(got.contains("`(function) def internal_representation(self) -> String`"));

        // 認得的那幾個，連數字實體。
        assert_eq!(
            entities("a &lt;b&gt; &amp; &quot;c&quot; &#39;d&#39; &#x41;"),
            "a <b> & \"c\" 'd' A"
        );
        // 認不得的原樣留着——「Smith & Sons」裏那個 `&` 遠比實體常見。
        assert_eq!(
            entities("Smith & Sons &verylongthing; &"),
            "Smith & Sons &verylongthing; &"
        );
    }

    #[test]
    fn a_backslash_ending_a_line_is_a_line_break_and_is_not_shown() {
        let raw = "#### Args:\n&nbsp;&nbsp;x: The first.\\\n\\\n&nbsp;&nbsp;y: The second.\\\n\nA path `C:\\\\`\n";
        let got = inline(raw);
        assert_eq!(
            got,
            "#### Args:\n\u{a0}\u{a0}x: The first.\n\u{a0}\u{a0}y: The second.\n\nA path `C:\\\\`"
        );
    }

    /// **片段不許照字面插進稿子裏**。
    ///
    /// 這一頭報的是 `snippetSupport: false`，所以這是一道底線：對方不守規矩的時
    /// 候，進稿子的也得是字，不是 `${1:}`。
    #[test]
    fn a_snippet_has_its_holes_filled_in_before_it_is_inserted() {
        let offered = |m: &str| match read(m, 1) {
            Notice::Answer { offers, .. } => offers,
            other => panic!("是一條回答：{other:?}"),
        };
        let snippet = r#"{"id":4,"result":[{"label":"counted(…)","insertText":"counted(${1:text})$0","insertTextFormat":2}]}"#;
        assert_eq!(offered(snippet)[0].insert, "counted(text)");
        // 說是字面（1）就照字面——那一串裏的 `$` 是人家真要的字。
        let plain =
            r#"{"id":4,"result":[{"label":"x","insertText":"cost$1","insertTextFormat":1}]}"#;
        assert_eq!(offered(plain)[0].insert, "cost$1");
        // 一根光禿禿的序號没有字；轉義脫一層；`|甲,乙|` 留頭一個。
        assert_eq!(without_the_holes("a${1}b"), "ab");
        assert_eq!(without_the_holes("\\$x"), "$x");
        assert_eq!(without_the_holes("${1|甲,乙|}"), "甲");
        assert_eq!(without_the_holes("${1:${2:裏}}"), "裏", "洞裏還有洞");
    }

    /// **簽名那一答的兩種參數寫法**。
    ///
    /// 協議說 `parameters[].label` 可以是一對 UTF-16 下標，也可以是一個名字
    /// ——rust-analyzer 給下標，pylsp 給名字，兩種都要認。
    #[test]
    fn a_signature_says_which_parameter_is_being_filled() {
        let help = |m: &str| match read(m, 1) {
            Notice::Answer { signature, .. } => signature,
            other => panic!("是一條回答：{other:?}"),
        };
        let answered = |m: &str| help(m).map(|h| h.all[0].clone());
        // 下標那一種：`&mut self` 是第 0 個，`value: T` 是第 1 個。
        let by_index = r#"{"id":4,"result":{"signatures":[{"label":"fn push(&mut self, value: T)","parameters":[{"label":[8,17]},{"label":[19,27]}]}],"activeSignature":0,"activeParameter":1}}"#;
        let one = answered(by_index).expect("有一條");
        assert_eq!(one.label, "fn push(&mut self, value: T)");
        assert_eq!(one.active, Some((19, 27)));
        assert_eq!(&one.label[19..27], "value: T", "那一段正是第二個參數");

        // 名字那一種：在簽名裏找它。
        let by_name = r#"{"id":4,"result":{"signatures":[{"label":"def push(self, value)","parameters":[{"label":"self"},{"label":"value"}]}],"activeParameter":1}}"#;
        let one = answered(by_name).expect("有一條");
        assert_eq!(one.active, Some((15, 20)));
        assert_eq!(&one.label[15..20], "value");

        // Warning: **找不到那個名字就當没說**——寧可不加重，也不許加重錯的那一段。
        let wrong = r#"{"id":4,"result":{"signatures":[{"label":"def push(self, value)","parameters":[{"label":"nowhere"}]}],"activeParameter":0}}"#;
        assert_eq!(answered(wrong).expect("有一條").active, None);

        // 一條都没有：没什麼可畫。
        assert_eq!(help(r#"{"id":4,"result":{"signatures":[]}}"#), None);
        assert_eq!(help(r#"{"id":4,"result":null}"#), None);
    }

    fn signature_help(message: serde_json::Value) -> SignatureHelp {
        match read(&message.to_string(), 1) {
            Notice::Answer {
                signature: Some(help),
                ..
            } => help,
            other => panic!("a signature: {other:?}"),
        }
    }

    /// The text of `label` that `active` picks.
    fn picked(one: &Signature) -> Option<String> {
        one.active
            .map(|(a, b)| one.label.chars().skip(a).take(b - a).collect())
    }

    /// **Every overload is kept**, with the one the server says is in use; the
    /// answer's `activeParameter` holds for each overload that says none of
    /// its own, one that says `null` has none, and a number past the
    /// parameters picks nothing.
    #[test]
    fn a_signature_answer_keeps_every_overload() {
        let help = signature_help(serde_json::json!({"id": 4, "result": {
            "activeSignature": 1,
            "activeParameter": 1,
            "signatures": [
                {"label": "int clamp(int v, int lo, int hi)", "parameters": [{"label": [10, 15]}, {"label": [17, 23]}, {"label": [25, 31]}]},
                {"label": "float clamp(float v, float lo)", "parameters": [{"label": [12, 19]}, {"label": [21, 29]}]},
                {"label": "int clamp(int v)", "parameters": [{"label": [10, 15]}], "activeParameter": 0},
                {"label": "int clamp()", "parameters": [], "activeParameter": null},
                {"label": "int clamp(int v)", "parameters": [{"label": [10, 15]}]},
            ],
        }}));
        assert_eq!(help.all.len(), 5);
        assert_eq!(help.active, Some(1));
        assert_eq!(
            picked(&help.all[0]).as_deref(),
            Some("int lo"),
            "the answer's own number"
        );
        assert_eq!(picked(&help.all[1]).as_deref(), Some("float lo"));
        assert_eq!(
            picked(&help.all[2]).as_deref(),
            Some("int v"),
            "its own number wins"
        );
        assert_eq!(help.all[3].active, None, "null: none");
        assert_eq!(
            help.all[4].active, None,
            "the second of one parameter: none"
        );

        let without = signature_help(
            serde_json::json!({"id": 4, "result": {"signatures": [{"label": "f()"}]}}),
        );
        assert_eq!(without.active, None, "not said");
        assert_eq!(without.all[0].active, None);
    }

    /// **A parameter named in the label is looked for from the bracket on,
    /// each past the last**: `e` is the parameter, not the `e` of `def`; a
    /// name that is also the function's is found in the brackets.
    #[test]
    fn a_parameter_s_name_is_looked_for_in_order() {
        let one = |label: &str, names: &[&str], nth: usize| {
            let parameters: Vec<_> = names
                .iter()
                .map(|n| serde_json::json!({"label": n}))
                .collect();
            let help = signature_help(serde_json::json!({"id": 4, "result": {
                "signatures": [{"label": label, "parameters": parameters}], "activeParameter": nth,
            }}));
            let one = help.all[0].clone();
            (one.active, picked(&one))
        };
        assert_eq!(
            one("def f(self, e)", &["self", "e"], 1),
            (Some((12, 13)), Some("e".to_string()))
        );
        assert_eq!(
            one("def size(size, step)", &["size", "step"], 0),
            (Some((9, 13)), Some("size".to_string()))
        );
        assert_eq!(
            one("def pair(a, a)", &["a", "a"], 1),
            (Some((12, 13)), Some("a".to_string())),
            "the second `a` is the second"
        );
        assert_eq!(
            one("clamp(value: float, a: float)", &["value", "a"], 1),
            (Some((20, 21)), Some("a".to_string())),
            "the word `a`, not the letter in `float`"
        );
        assert_eq!(
            one("text(fill: color, body: content)", &["fill:", "body:"], 1)
                .1
                .as_deref(),
            Some("body:")
        );
        // A name before it that is not there does not move the search.
        assert_eq!(
            one("def f(x, y)", &["nowhere", "y"], 1).1.as_deref(),
            Some("y")
        );
    }

    /// **The offsets are UTF-16**, and a label with 漢字 and an astral
    /// character before the parameter is counted in characters here.
    #[test]
    fn a_parameter_s_offsets_are_utf16_in_a_label_with_cjk() {
        // `fn 數字𝑥(` is 3 + 2 + 2 (one astral) + 1 = 8 UTF-16 units.
        let label = "fn 數字𝑥(值: u8, 名: &str)";
        let help = signature_help(serde_json::json!({"id": 4, "result": {
            "signatures": [{"label": label, "parameters": [{"label": [8, 13]}, {"label": [15, 22]}]}], "activeParameter": 1,
        }}));
        assert_eq!(picked(&help.all[0]).as_deref(), Some("名: &str"));
        let past = signature_help(serde_json::json!({"id": 4, "result": {
            "signatures": [{"label": label, "parameters": [{"label": [8, 90]}]}], "activeParameter": 0,
        }}));
        assert_eq!(past.all[0].active, None, "past the end: nothing");
    }

    /// **A bare string is plain text, a `MarkupContent` says which it is**,
    /// for the overload's documentation and the parameter's.
    #[test]
    fn a_signature_s_documentation_says_its_kind() {
        let help = signature_help(
            serde_json::json!({"id": 4, "result": {"activeParameter": 0, "signatures": [{
                "label": "f(a)",
                "documentation": "Plain *text*.",
                "parameters": [{"label": "a", "documentation": {"kind": "markdown", "value": "The **a**."}}],
            }, {
                "label": "g(b)",
                "documentation": {"kind": "plaintext", "value": "Also plain."},
                "parameters": [{"label": "b", "documentation": "  "}],
            }]}}),
        );
        assert_eq!(
            help.all[0].doc,
            Some(Doc {
                text: "Plain *text*.".into(),
                markdown: false
            })
        );
        assert_eq!(
            help.all[0].param_doc,
            Some(Doc {
                text: "The **a**.".into(),
                markdown: true
            })
        );
        assert_eq!(
            help.all[1].doc,
            Some(Doc {
                text: "Also plain.".into(),
                markdown: false
            })
        );
        assert_eq!(help.all[1].param_doc, None, "blank: none");
    }

    /// The kind of each run of line `row` of what [`Signature::shown`] gives.
    fn shown_kinds(shown: &SignatureShown, row: usize) -> Vec<(crate::markdown::Kind, String)> {
        let text: Vec<char> = shown
            .text
            .split('\n')
            .nth(row)
            .unwrap_or("")
            .chars()
            .collect();
        let code = shown
            .code
            .iter()
            .find(|c| c.line == row)
            .expect("the row is a code row");
        code.spans
            .iter()
            .map(|s| (s.kind, text[s.start..s.end].iter().collect()))
            .collect()
    }

    /// **The label is coloured by the page's grammar, in every language**,
    /// read as code and never as Markdown; Typst's is read as code after a
    /// `#`, and a language with no grammar gets the one ink of inline code.
    #[test]
    fn a_signature_is_coloured_by_the_page_s_grammar() {
        use crate::code::{Language, Token};
        use crate::markdown::Kind;
        let cases: &[(Language, &str, Token, &str)] = &[
            (
                Language::Rust,
                "fn push(&mut self, value: *mut T)",
                Token::Keyword,
                "fn",
            ),
            (
                Language::Python,
                "def tally(words: list[str], limit: int = 8) -> int",
                Token::Keyword,
                "def",
            ),
            (
                Language::Mojo,
                "def tally(words: List[String], limit: Int) raises -> Int",
                Token::Keyword,
                "raises",
            ),
            (
                Language::Go,
                "func Tally(words []string) (n int, err error)",
                Token::Keyword,
                "func",
            ),
            (
                Language::C,
                "int tally(const char *words, size_t n)",
                Token::Keyword,
                "const",
            ),
            (
                Language::TypeScript,
                "function tally(words: string[], limit?: number): number",
                Token::Keyword,
                "function",
            ),
            (
                Language::Typst,
                "text(fill: color, size: length) -> content",
                Token::Function,
                "text",
            ),
        ];
        for &(language, label, token, word) in cases {
            let one = Signature {
                label: label.into(),
                ..Signature::default()
            };
            let shown = one.shown(Some(language));
            assert_eq!(
                shown.text, label,
                "{language:?}: the label as written, `*` and all"
            );
            assert_eq!(shown.label_rows, 1);
            let kinds = shown_kinds(&shown, 0);
            assert!(
                kinds
                    .iter()
                    .any(|(k, w)| *k == Kind::Token(token) && w == word),
                "{language:?}: `{word}` is {token:?} in {kinds:?}"
            );
            assert!(
                !kinds
                    .iter()
                    .any(|(k, _)| matches!(k, Kind::Emphasis | Kind::Strong)),
                "{language:?}: no Markdown"
            );
        }
        // Typst: the `#` the grammar read is not in the text, and the runs
        // stand on the label's own characters.
        let typst = Signature {
            label: "text(fill: color)".into(),
            ..Signature::default()
        }
        .shown(Some(Language::Typst));
        assert!(
            shown_kinds(&typst, 0)
                .iter()
                .any(|(k, w)| *k == Kind::Token(Token::Function) && w == "text"),
            "{:?}",
            shown_kinds(&typst, 0)
        );

        let unknown = Signature {
            label: "tally(*words, **limit)".into(),
            ..Signature::default()
        }
        .shown(None);
        assert_eq!(
            shown_kinds(&unknown, 0),
            vec![(Kind::Code, "tally(*words, **limit)".to_string())],
            "inline code's ink"
        );
    }

    /// **The parameter is found on the line it is drawn on**: one starting on
    /// a line break starts on the next line, one running over a break stops at
    /// its line's end, and a `\r\n` label's `\r` is counted by the server's
    /// offsets and not drawn. Typst's text after the call is code too, and a
    /// plain doc loses its blank lines at both ends.
    #[test]
    fn a_signature_s_parameter_and_lines_hold_at_the_edges() {
        use crate::code::{Language, Token};
        let at = |label: &str, active: (usize, usize)| {
            Signature {
                label: label.into(),
                active: Some(active),
                ..Signature::default()
            }
            .shown(Some(Language::Rust))
        };
        // `f(\n` is 3 characters: the break is the third.
        assert_eq!(
            at("f(\na: u8,\nb: u8)", (2, 7)).accent,
            Some((1, 0, 4)),
            "from the break: the next line"
        );
        assert_eq!(
            at("f(\na: u8,\nb: u8)", (3, 14)).accent,
            Some((1, 0, 6)),
            "over a break: cut at the line's end"
        );
        let crlf = at("f(\r\na: u8,\r\nb: u8)", (12, 17));
        assert_eq!(crlf.text, "f(\na: u8,\nb: u8)", "no `\r` drawn");
        assert_eq!(
            crlf.accent,
            Some((2, 0, 5)),
            "`b: u8`, counted with the `\r`s"
        );
        assert_eq!(
            at("f(\r\na: u8)", (2, 8)).accent,
            Some((1, 0, 4)),
            "from the `\r`: the next line"
        );

        let typst = Signature {
            label: "text(fill: color) -> content".into(),
            ..Signature::default()
        }
        .shown(Some(Language::Typst));
        let kinds = shown_kinds(&typst, 0);
        assert!(
            kinds
                .iter()
                .any(|(k, w)| *k == crate::markdown::Kind::Token(Token::Operator) && w == "->"),
            "{kinds:?}"
        );
        assert!(
            kinds
                .iter()
                .any(|(k, w)| *k == crate::markdown::Kind::Token(Token::Function) && w == "text"),
            "{kinds:?}"
        );
        assert!(
            kinds
                .iter()
                .all(|(_, w)| !w.contains('#') && !w.contains('{') && !w.contains('}')),
            "{kinds:?}"
        );

        let plain = Signature {
            label: "f()".into(),
            doc: Some(Doc {
                text: "\n  \nTakes nothing.\n\n".into(),
                markdown: false,
            }),
            ..Signature::default()
        }
        .shown(None);
        assert_eq!(plain.text, "f()\n\nTakes nothing.");
    }

    /// **Under the label, the parameter's documentation whole, then the first
    /// paragraph of the overload's**; plain text is drawn as written, code in
    /// Markdown is coloured, and the parameter being filled is found on its
    /// line of a label written over several.
    #[test]
    fn a_signature_shows_its_docs_under_it() {
        use crate::code::{Language, Token};
        let one = Signature {
            label: "fn push(\n    &mut self,\n    value: T,\n)".into(),
            active: Some((28, 36)),
            param_doc: Some(Doc {
                text: "The value, as in:\n```rust\nlet n: u8 = 1;\n```".into(),
                markdown: true,
            }),
            doc: Some(Doc {
                text: "Appends an element.\n\n# Panics\n\nWhen full.".into(),
                markdown: true,
            }),
        };
        let shown = one.shown(Some(Language::Rust));
        assert_eq!(shown.label_rows, 4);
        assert_eq!(shown.label(), "fn push(\n    &mut self,\n    value: T,\n)");
        assert_eq!(
            shown.accent,
            Some((2, 4, 12)),
            "`value: T` on the third line"
        );
        let rows: Vec<&str> = shown.text.split('\n').collect();
        assert_eq!(
            &rows[4..],
            &[
                "",
                "The value, as in:",
                "`let n: u8 = 1;`",
                "",
                "Appends an element.",
                "…"
            ]
        );
        assert!(shown_kinds(&shown, 6)
            .iter()
            .any(|(k, w)| *k == crate::markdown::Kind::Token(Token::Keyword) && w == "let"));

        let plain = Signature {
            label: "f(a)".into(),
            doc: Some(Doc {
                text: "Takes *a*.\nReturns it.".into(),
                markdown: false,
            }),
            ..Signature::default()
        }
        .shown(None);
        assert_eq!(plain.text, "f(a)\n\nTakes *a*.\nReturns it.");
        let verbatim: Vec<usize> = plain
            .code
            .iter()
            .filter(|c| c.spans.is_empty())
            .map(|c| c.line)
            .collect();
        assert_eq!(
            verbatim,
            vec![2, 3],
            "plain text is drawn as written, not as Markdown"
        );

        // No label: the documentation alone, and nothing of it is code.
        let prose = Signature {
            doc: Some(Doc {
                text: "Prints to the standard output.".into(),
                markdown: true,
            }),
            ..Signature::default()
        }
        .shown(Some(Language::Rust));
        assert_eq!(
            (prose.label_rows, prose.text.as_str()),
            (0, "Prints to the standard output.")
        );
        assert!(prose.code.is_empty(), "prose is never coloured as code");
    }

    /// **補全的兩種回答，以及「顯示的」與「打進去的」不是同一個字串**（#53 ④）。
    #[test]
    fn a_completion_answers_in_two_shapes_and_label_is_not_insert() {
        let offered = |m: &str| match read(m, 1) {
            Notice::Answer { offers, .. } => offers,
            other => panic!("是一條回答：{other:?}"),
        };

        // 裸的一串。
        let bare = r#"{"id":4,"result":[{"label":"count()","insertText":"count","kind":2,"detail":"fn() -> usize"}]}"#;
        let got = offered(bare);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].label, "count()", "單子上看見的");
        assert_eq!(got[0].insert, "count", "Warning: 真打進檔案的是這個");
        assert_eq!(got[0].kind, 2);
        assert_eq!(got[0].detail.as_deref(), Some("fn() -> usize"));
        assert_eq!(got[0].replacing, None, "没給範圍就什麽都不替換");

        // CompletionList，帶 textEdit——rust-analyzer 送的這一種。
        let list = r#"{"id":4,"result":{"isIncomplete":false,"items":[{"label":"counted","kind":3,"textEdit":{"newText":"counted","range":{"start":{"line":6,"character":17},"end":{"line":6,"character":19}}}}]}}"#;
        let got = offered(list);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].insert, "counted");
        assert_eq!(
            got[0].replacing.map(|r| (r.from, r.to)),
            Some((17, 19)),
            "Warning: 替換掉已經打出來的那兩個碼元"
        );

        // InsertReplaceEdit：要的是 replace 那一段（「現在那個詞」）。
        let both = r#"{"id":4,"result":[{"label":"x","textEdit":{"newText":"x","insert":{"start":{"line":0,"character":4},"end":{"line":0,"character":5}},"replace":{"start":{"line":0,"character":4},"end":{"line":0,"character":9}}}}]}"#;
        assert_eq!(
            offered(both)[0].replacing.map(|r| (r.from, r.to)),
            Some((4, 9)),
            "replace，不是 insert"
        );

        // 没東西可提是 `null` 或空的，不是錯。
        assert!(offered(r#"{"id":4,"result":null}"#).is_empty());
        assert!(offered(r#"{"id":4,"result":{"items":[]}}"#).is_empty());

        // Warning: 三種回答互不誤讀。
        assert!(
            offered(r#"{"id":3,"result":{"contents":"一句話"}}"#).is_empty(),
            "hover 裏没有候選"
        );
        match read(bare, 1) {
            Notice::Answer { places, told, .. } => {
                assert!(
                    places.is_empty() && told.is_none(),
                    "補全裏没有地方也没有說明"
                )
            }
            other => panic!("{other:?}"),
        }
    }

    /// Warning: 這個編輯器自己的測試檔就叫「第一章.md」。A URI that does not escape
    /// them is a file that silently never gets an answer.
    #[test]
    fn a_path_with_chinese_in_it_survives_the_round_trip() {
        for path in [
            "/tmp/第一章.md",
            "/tmp/a b/c.rs",
            "/tmp/plain.rs",
            "/tmp/100%/x.go",
        ] {
            let uri = uri_of(Path::new(path));
            assert!(uri.starts_with("file:///"), "{uri}");
            assert!(uri.is_ascii(), "a URI is ASCII or it is not a URI: {uri}");
            assert_eq!(path_of(&uri), Some(PathBuf::from(path)), "{uri}");
        }
    }

    #[test]
    fn what_we_send_is_json_and_says_what_it_means() {
        let text = "let x = \"引\";\n\t1\n";
        let open = did_open(Path::new("/tmp/a.rs"), "rust", 1, text);
        let parsed: serde_json::Value = serde_json::from_str(&open).expect("valid JSON");
        assert_eq!(parsed["method"], "textDocument/didOpen");
        assert_eq!(parsed["params"]["textDocument"]["languageId"], "rust");
        assert_eq!(
            parsed["params"]["textDocument"]["text"], text,
            "正文一字不差"
        );
        let change = did_change(Path::new("/tmp/a.rs"), 2, text);
        let parsed: serde_json::Value = serde_json::from_str(&change).expect("valid JSON");
        assert_eq!(parsed["params"]["contentChanges"][0]["text"], text);
        assert_eq!(parsed["params"]["textDocument"]["version"], 2);
        // …and the rest are JSON too.
        for message in [
            initialize(1, Path::new("/tmp"), None),
            initialized(),
            shutdown(2),
            exit(),
            answer_with("3", "null"),
        ] {
            serde_json::from_str::<serde_json::Value>(&message).expect(&message);
        }
    }

    /// A control character in the file must not make the message unparseable.
    #[test]
    fn a_stray_control_character_is_escaped_rather_than_sent_raw() {
        let open = did_open(Path::new("/a.rs"), "rust", 1, "a\u{1}b");
        let parsed: serde_json::Value = serde_json::from_str(&open).expect("valid JSON");
        assert_eq!(parsed["params"]["textDocument"]["text"], "a\u{1}b");
    }

    /// **回退那一段：跳過圍欄與分隔線，只取第一段**。
    #[test]
    fn the_first_paragraph_of_a_hover_is_the_prose_not_the_signature() {
        // rust-analyzer 對 `println!` 的 hover，形狀是量出來的。
        let told = "```rust\nstd::macros\n```\n\n```rust\nmacro_rules! println\n```\n\n---\n\nPrints to the standard output, with a newline.\n\nOn all platforms, the newline is the LINE FEED character.\n";
        assert_eq!(
            first_paragraph(told).as_deref(),
            Some("Prints to the standard output, with a newline.\n…"),
            "一段，後面還有就單排一個 …"
        );
        // 最後一段：没有 `…`。
        let one = "```rust\nfn f()\n```\n\n---\n\nDoes a thing.\n";
        assert_eq!(first_paragraph(one).as_deref(), Some("Does a thing."));
        // 一段可以是好幾行，空行才斷。
        let two = "---\n\nOne line\nand its continuation.\n\nNext paragraph.\n";
        assert_eq!(
            first_paragraph(two).as_deref(),
            Some("One line\nand its continuation.\n…")
        );
        // 只有簽名，没有散文：什麼都不畫。
        assert_eq!(first_paragraph("```rust\nfn f()\n```\n"), None);

        // **真正遞進來的是過了 `inline` 的那一份**。上面那幾格餵的是服務器
        // 給的原文，而 `Told::text` 早被 `inline` 拆過圍欄了——這幾格走的是產線
        // 上那條路，不走一遍就看不見「跳圍欄」那道閘有沒有開。
        assert_eq!(
            first_paragraph(&inline(told)).as_deref(),
            Some("Prints to the standard output, with a newline.\n…"),
            "產線上的形狀：圍欄已經變成行內代碼"
        );
        assert_eq!(
            first_paragraph(&inline(one)).as_deref(),
            Some("Does a thing.")
        );
        assert_eq!(first_paragraph(&inline("```rust\nfn f()\n```\n")), None);
        // 真散文裏的行內代碼不許被當成簽名跳掉。
        assert_eq!(
            first_paragraph("`甲` 和 `乙` 都是字。\n").as_deref(),
            Some("`甲` 和 `乙` 都是字。")
        );
    }

    /// **A rename's edits in both of the protocol's shapes** (#54):
    /// `changes`, a map of URI to edits, and `documentChanges`,
    /// a list of per-file edits — rust-analyzer sends the second.
    #[test]
    fn a_workspace_edit_is_read_in_both_shapes() {
        let changes = r#"{"jsonrpc":"2.0","id":7,"result":{"changes":{"file:///a/b.rs":[{"range":{"start":{"line":1,"character":8},"end":{"line":1,"character":9}},"newText":"b"}]}}}"#;
        let Notice::Answer { edits, .. } = read(changes, 1) else {
            panic!()
        };
        assert_eq!(
            edits,
            vec![TextEdit {
                path: PathBuf::from("/a/b.rs"),
                from: (1, 8),
                to: (1, 9),
                text: "b".into()
            }]
        );
        let documents = r#"{"jsonrpc":"2.0","id":7,"result":{"documentChanges":[{"textDocument":{"uri":"file:///a/b.rs","version":3},"edits":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":2}},"newText":"pub"},{"range":{"start":{"line":4,"character":1},"end":{"line":4,"character":1}},"newText":"x"}]},{"kind":"create","uri":"file:///a/c.rs"}]}}"#;
        let Notice::Answer { edits, .. } = read(documents, 1) else {
            panic!()
        };
        assert_eq!(edits.len(), 2, "two edits; the file creation is left out");
        assert_eq!(edits[1].from, (4, 1));
        let refused = r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32602,"message":"No references found at position"}}"#;
        let Notice::Answer { edits, error, .. } = read(refused, 1) else {
            panic!()
        };
        assert!(edits.is_empty());
        assert_eq!(error.as_deref(), Some("No references found at position"));
    }

    /// **Code actions: a `CodeAction` with an edit, one with a command, a
    /// bare `Command`, and a disabled one left out.**
    #[test]
    fn code_actions_are_read_with_their_edits_and_commands() {
        let message = r#"{"jsonrpc":"2.0","id":8,"result":[
            {"title":"Prefix with _","kind":"quickfix","edit":{"changes":{"file:///a/b.rs":[{"range":{"start":{"line":1,"character":8},"end":{"line":1,"character":8}},"newText":"_"}]}}},
            {"title":"Extract","kind":"refactor","command":{"title":"Extract","command":"x.extract","arguments":[{"at":3}]}},
            {"title":"Organize","command":"x.organize","arguments":["a"]},
            {"title":"Inline","kind":"refactor.inline","disabled":{"reason":"nothing to inline"}}
        ]}"#;
        let Notice::Answer { actions, .. } = read(message, 1) else {
            panic!()
        };
        let titles: Vec<&str> = actions.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(titles, vec!["Prefix with _", "Extract", "Organize"]);
        assert_eq!(actions[0].edits.len(), 1);
        assert_eq!(
            actions[1].command,
            Some(("x.extract".to_string(), r#"[{"at":3}]"#.to_string()))
        );
        assert_eq!(
            actions[2].command,
            Some(("x.organize".to_string(), r#"["a"]"#.to_string()))
        );
    }

    /// **The server asks for an edit** (`workspace/applyEdit`), with a string
    /// id or a number one, and the diagnostics keep their raw form.
    #[test]
    fn an_apply_edit_request_and_raw_diagnostics_are_read() {
        let message = r#"{"jsonrpc":"2.0","id":"4","method":"workspace/applyEdit","params":{"edit":{"changes":{"file:///a/b.rs":[{"range":{"start":{"line":0,"character":3},"end":{"line":0,"character":7}},"newText":"start"}]}}}}"#;
        let Notice::ApplyEdit { id, edits } = read(message, 1) else {
            panic!()
        };
        assert_eq!(id, "\"4\"");
        assert_eq!(edits[0].text, "start");
        assert_eq!(
            applied(&id, true),
            r#"{"jsonrpc":"2.0","id":"4","result":{"applied":true}}"#
        );
        let said = r#"{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":"file:///a/b.rs","diagnostics":[{"range":{"start":{"line":2,"character":0},"end":{"line":3,"character":1}},"message":"unused","code":"E1"}]}}"#;
        let Notice::Said { raw, .. } = read(said, 1) else {
            panic!()
        };
        assert_eq!(raw.len(), 1);
        assert_eq!((raw[0].0, raw[0].1), (2, 3));
        assert!(raw[0].2.contains(r#""code":"E1""#));
        let asked = code_action(5, Path::new("/a/b.rs"), (2, 0), (2, 4), &[raw[0].2.clone()]);
        assert!(
            asked.contains(r#""diagnostics":[{"#) && asked.contains("unused"),
            "{asked}"
        );
    }

    /// **tinymist's two answers the page window reads**, in the
    /// shapes 0.15.12 sent them: a page in memory, a page past the end, and
    /// the preview task's data plane. A compile error is an `error`.
    #[test]
    fn a_page_and_a_preview_task_are_read_off_tinymist_s_answers() {
        let page = r#"{"jsonrpc":"2.0","id":9,"result":{"items":[{"page":20,"data":"iVBORw0K"}],"total_pages":49}}"#;
        let Notice::Answer { executed, .. } = read(page, 1) else {
            panic!()
        };
        assert_eq!(
            executed,
            Some(Executed::Pages {
                total: Some(49),
                pages: vec![(20, "iVBORw0K".into())]
            })
        );
        let past = r#"{"jsonrpc":"2.0","id":9,"result":{"items":[],"total_pages":49}}"#;
        let Notice::Answer { executed, .. } = read(past, 1) else {
            panic!()
        };
        assert_eq!(
            executed,
            Some(Executed::Pages {
                total: Some(49),
                pages: Vec::new()
            })
        );
        let started = r#"{"jsonrpc":"2.0","id":3,"result":{"staticServerPort":null,"staticServerAddr":null,"dataPlanePort":57960,"isPrimary":false}}"#;
        let Notice::Answer { executed, .. } = read(started, 1) else {
            panic!()
        };
        assert_eq!(executed, Some(Executed::Preview { data_plane: 57960 }));
        let failed = r#"{"jsonrpc":"2.0","id":9,"error":{"code":-32603,"message":"failed to compile: unknown variable"}}"#;
        let Notice::Answer {
            executed, error, ..
        } = read(failed, 1)
        else {
            panic!()
        };
        assert_eq!(
            (executed, error.as_deref()),
            (None, Some("failed to compile: unknown variable"))
        );
        // Anybody else's answer is none of this.
        let Notice::Answer { executed, .. } = read(r#"{"jsonrpc":"2.0","id":4,"result":null}"#, 1)
        else {
            panic!()
        };
        assert_eq!(executed, None);
    }

    /// **A deprecated item is known as one** — by the field or by the tag,
    /// as helix reads it — and the panel crosses it out.
    #[test]
    fn a_deprecated_completion_is_marked() {
        let items = serde_json::json!([
            {"label": "old", "deprecated": true},
            {"label": "older", "tags": [1]},
            {"label": "new", "kind": 3}
        ]);
        let got: Vec<(String, bool, i64)> = super::offers(Some(&items))
            .into_iter()
            .map(|o| (o.label, o.deprecated, o.kind))
            .collect();
        assert_eq!(
            got,
            [
                ("old".into(), true, 0),
                ("older".into(), true, 0),
                ("new".into(), false, 3)
            ]
        );
    }
}
