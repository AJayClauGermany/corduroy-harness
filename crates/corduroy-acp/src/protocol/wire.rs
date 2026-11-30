//! JSON-RPC 2.0 as the Agent Client Protocol frames it over a pipe: one message to a line.
//!
//! A message is a request (`id`, `method`, `params`), a notification (a request with no
//! `id`, which gets no answer) or a response (`id`, and `result` or `error`). Each is one
//! line of JSON with no line end inside it. Both sides of the protocol read and write the
//! same way, so both use this.

use std::io::{BufRead as _, BufReader, Read, Write};
use std::sync::mpsc;
use std::thread;

use serde_json::{Value, json};

/// The longest line read: a prompt may carry a picture, and nothing honest is longer.
pub(super) const MAX_LINE: usize = 64 * 1024 * 1024;

/// The JSON-RPC error code for a line that was not JSON.
pub(super) const PARSE: i64 = -32700;
/// For JSON that was not a message.
pub(super) const INVALID_REQUEST: i64 = -32600;
/// For a method the side asked does not have.
pub(super) const METHOD_NOT_FOUND: i64 = -32601;
/// For parameters that are not what the method takes.
pub(super) const INVALID_PARAMS: i64 = -32602;
/// For a request that could not be carried out.
pub(super) const INTERNAL: i64 = -32603;
/// For something the request names (a session) that is not there.
pub(super) const NOT_FOUND: i64 = -32002;

/// Why a request was not carried out, as its response says.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Failure {
    pub(super) code: i64,
    pub(super) message: String,
    pub(super) data: Option<Value>,
}

impl Failure {
    pub(super) fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// With `data`, which says more to a program than the message does.
    pub(super) fn with(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    pub(super) fn invalid(why: impl Into<String>) -> Self {
        Self::new(INVALID_PARAMS, why)
    }

    pub(super) fn internal(why: impl Into<String>) -> Self {
        Self::new(INTERNAL, why)
    }

    pub(super) fn not_found(what: impl Into<String>) -> Self {
        Self::new(NOT_FOUND, what)
    }

    pub(super) fn no_method(method: &str) -> Self {
        Self::new(
            METHOD_NOT_FOUND,
            format!("`{method}` is not a method this side has"),
        )
    }

    fn to_json(&self) -> Value {
        let mut error = json!({"code": self.code, "message": self.message});
        if let (Some(data), Some(fields)) = (&self.data, error.as_object_mut()) {
            fields.insert("data".to_owned(), data.clone());
        }
        error
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

/// One message read from the other side.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Incoming {
    /// It asks for something, and waits for a response that names `id`.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
    /// It tells something, and expects no answer.
    Notification { method: String, params: Value },
    /// It answers the request this side sent as `id`.
    Response {
        id: Value,
        outcome: Result<Value, Failure>,
    },
}

/// What the `error` of a response says.
fn failure_of(error: &Value) -> Failure {
    Failure {
        code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
        message: error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        data: error.get("data").cloned(),
    }
}

/// The message `line` holds.
///
/// # Errors
///
/// What to answer the other side with, where the line is no message.
pub(super) fn parse(line: &str) -> Result<Incoming, Failure> {
    let value: Value = serde_json::from_str(line)
        .map_err(|error| Failure::new(PARSE, format!("not JSON: {error}")))?;
    let Value::Object(mut fields) = value else {
        return Err(Failure::new(INVALID_REQUEST, "a message is a JSON object"));
    };
    let id = fields.remove("id").filter(|id| !id.is_null());
    let params = fields.remove("params").unwrap_or(Value::Null);
    match (fields.remove("method"), id) {
        (Some(Value::String(method)), Some(id)) => Ok(Incoming::Request { id, method, params }),
        (Some(Value::String(method)), None) => Ok(Incoming::Notification { method, params }),
        (Some(_), _) => Err(Failure::new(INVALID_REQUEST, "`method` is a string")),
        (None, Some(id)) => {
            let outcome = fields.remove("error").map_or_else(
                || Ok(fields.remove("result").unwrap_or(Value::Null)),
                |error| Err(failure_of(&error)),
            );
            Ok(Incoming::Response { id, outcome })
        }
        (None, None) => Err(Failure::new(
            INVALID_REQUEST,
            "a message has a `method` or an `id`",
        )),
    }
}

/// Where messages are sent: each is handed to a thread that writes it, so that sending
/// never waits on the other side reading, wherever it is sent from.
#[derive(Debug, Clone)]
pub(super) struct Sender {
    lines: mpsc::Sender<String>,
}

impl Sender {
    /// A sender that writes to `write`, on a thread named `thread`. The thread ends when
    /// every clone of the sender is gone, or `write` can no longer be written to.
    ///
    /// # Errors
    ///
    /// If the thread could not be started.
    pub(super) fn over(mut write: Box<dyn Write + Send>, thread: &str) -> Result<Self, String> {
        let (lines, written) = mpsc::channel::<String>();
        thread::Builder::new()
            .name(thread.to_owned())
            .spawn(move || write_lines(&mut *write, &written))
            .map_err(|error| error.to_string())?;
        Ok(Self { lines })
    }

    /// Send `message`. A message for a side that is gone has nobody to reach.
    fn send(&self, message: &Value) {
        // `to_string` writes no line end, and escapes those inside a string.
        drop(self.lines.send(message.to_string()));
    }

    /// Answer the request `id` with `result`.
    pub(super) fn respond(&self, id: &Value, result: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    /// Answer the request `id` with why it was not carried out.
    pub(super) fn fail(&self, id: &Value, failure: &Failure) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "error": failure.to_json()}));
    }

    /// Tell the other side `method`, with no answer expected.
    pub(super) fn notify(&self, method: &str, params: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Ask the other side for `method` as the request `id`.
    pub(super) fn request(&self, id: u64, method: &str, params: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }
}

/// Write each line handed over to `write`, until nobody is left to hand one over or it
/// can no longer be written to.
fn write_lines(write: &mut dyn Write, written: &mpsc::Receiver<String>) {
    for line in written {
        let sent = write
            .write_all(line.as_bytes())
            .and_then(|()| write.write_all(b"\n"))
            .and_then(|()| write.flush());
        if sent.is_err() {
            return;
        }
    }
}

/// Read messages from `read` until it ends, handing each to `each`: a message, or what to
/// answer for a line that is none. A line longer than [`MAX_LINE`] ends the reading, since
/// what follows it cannot be told from its rest.
pub(super) fn read(read: impl Read, mut each: impl FnMut(Result<Incoming, Failure>)) {
    let mut reader = BufReader::new(read);
    let limit = u64::try_from(MAX_LINE)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    loop {
        let mut line = Vec::new();
        let taken = (&mut reader).take(limit).read_until(b'\n', &mut line);
        if !matches!(taken, Ok(read) if read > 0) {
            return;
        }
        if line.len() > MAX_LINE {
            each(Err(Failure::new(
                INVALID_REQUEST,
                "a message is one line, and this one is longer than any may be",
            )));
            return;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if !text.is_empty() {
            each(parse(text));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// Something to write to that can be read back.
    #[derive(Clone, Default)]
    struct Written(Arc<Mutex<Vec<u8>>>);

    impl Write for Written {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_line_is_a_request_a_notification_or_a_response() {
        let request = parse(r#"{"jsonrpc":"2.0","id":7,"method":"initialize","params":{"a":1}}"#);
        assert_eq!(
            request,
            Ok(Incoming::Request {
                id: json!(7),
                method: "initialize".to_owned(),
                params: json!({"a": 1}),
            })
        );
        let told = parse(r#"{"jsonrpc":"2.0","method":"session/cancel","params":{}}"#);
        assert!(
            matches!(told, Ok(Incoming::Notification { .. })),
            "{told:?}"
        );
        let answered = parse(r#"{"jsonrpc":"2.0","id":"a","result":{"ok":true}}"#);
        assert_eq!(
            answered,
            Ok(Incoming::Response {
                id: json!("a"),
                outcome: Ok(json!({"ok": true})),
            })
        );
        let failed = parse(r#"{"id":1,"error":{"code":-32601,"message":"no","data":3}}"#);
        let Ok(Incoming::Response {
            outcome: Err(failure),
            ..
        }) = failed
        else {
            panic!("{failed:?}");
        };
        assert_eq!(
            (failure.code, failure.message.as_str(), failure.data),
            (METHOD_NOT_FOUND, "no", Some(json!(3)))
        );
    }

    #[test]
    fn what_is_no_message_says_which_error_answers_it() {
        assert_eq!(parse("{").unwrap_err().code, PARSE);
        assert_eq!(parse("[1]").unwrap_err().code, INVALID_REQUEST);
        assert_eq!(parse("{}").unwrap_err().code, INVALID_REQUEST);
        assert_eq!(
            parse(r#"{"id":1,"method":4}"#).unwrap_err().code,
            INVALID_REQUEST
        );
    }

    #[test]
    fn messages_are_read_a_line_each_and_blank_lines_skipped() {
        let input = "{\"method\":\"a\"}\n\n  \nnot json\n{\"method\":\"b\"}";
        let mut seen = Vec::new();
        read(input.as_bytes(), |incoming| seen.push(incoming));
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert!(matches!(&seen[0], Ok(Incoming::Notification { method, .. }) if method == "a"));
        assert_eq!(seen[1].as_ref().unwrap_err().code, PARSE);
        // The last line has no line end, and is still read.
        assert!(matches!(&seen[2], Ok(Incoming::Notification { method, .. }) if method == "b"));
    }

    #[test]
    fn what_is_sent_is_one_line_whatever_it_holds() {
        let written = Written::default();
        let sender = Sender::over(Box::new(written.clone()), "test-writer").unwrap();
        sender.notify("say", &json!({"text": "two\nlines"}));
        sender.respond(&json!(1), &json!({}));
        sender.fail(&json!(2), &Failure::invalid("no").with(json!({"why": 1})));
        sender.request(3, "ask", &json!(null));
        drop(sender);
        // The thread writes until the last sender is gone.
        let text = loop {
            let text = String::from_utf8(written.0.lock().unwrap().clone()).unwrap();
            if text.lines().count() == 4 {
                break text;
            }
            thread::yield_now();
        };
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines[0]["params"]["text"], "two\nlines");
        assert_eq!(lines[1], json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        assert_eq!(lines[2]["error"]["data"], json!({"why": 1}));
        assert_eq!(lines[3]["method"], "ask");
    }
}
