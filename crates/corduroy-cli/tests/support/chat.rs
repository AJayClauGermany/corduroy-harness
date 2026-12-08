//! A fake chat-completions endpoint on the loopback interface, and an agent that asks it.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{Value, json};

/// The body of one HTTP request.
fn read_body(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        line.clear();
    }
    let mut body = vec![0; length];
    let _read = reader.read_exact(&mut body);
    String::from_utf8_lossy(&body).into_owned()
}

/// The requests a fake endpoint received, in order.
pub(crate) type Seen = Arc<Mutex<Vec<Value>>>;

/// A chat-completions endpoint that answers with `replies` in turn, and keeps each request.
pub(crate) fn model(replies: Vec<Value>) -> std::io::Result<(SocketAddr, Seen)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    thread::spawn(move || {
        for (stream, reply) in listener.incoming().flatten().zip(replies) {
            let request = serde_json::from_str(&read_body(&stream)).unwrap_or(Value::Null);
            if let Ok(mut seen) = kept.lock() {
                seen.push(request);
            }
            let body = reply.to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{body}",
                body.len()
            );
            let _written = (&stream).write_all(response.as_bytes());
        }
    });
    Ok((address, seen))
}

pub(crate) fn completion(message: &Value, finish: &str) -> Value {
    json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "created": 0,
        "model": "fake",
        "choices": [{"index": 0, "message": message, "finish_reason": finish}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
    })
}

pub(crate) fn tool_call(name: &str, arguments: &Value) -> Value {
    completion(
        &json!({
            "role": "assistant",
            "content": null,
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "function": {"name": name, "arguments": arguments.to_string()},
            }],
        }),
        "tool_calls",
    )
}

pub(crate) fn answer(text: &str) -> Value {
    completion(&json!({"role": "assistant", "content": text}), "stop")
}

/// An agent file using the fake model at `address`, with the Pi tools confined to the
/// workspace and going by their own names (`[tools]`), and the approval gate in `smart`
/// mode.
pub(crate) fn agent_file(address: SocketAddr, add_ons: &Path) -> String {
    format!(
        r#"
provider = "fake"
model = "fake-model"

[providers.fake]
kind = "openai-compatible"
base_url = "http://{address}/v1/chat/completions"
streaming = false

[kernels.shell]
kind = "shell"

[tools]
read = "pi-tools__read"
write = "pi-tools__write"
edit = "pi-tools__edit"
bash = "pi-tools__bash"
tree = "pi-tools__tree"

[[add-ons]]
name = "pi-tools"
path = "{tools}"
config = {{ kernel = "shell" }}
grants = {{ fs-read = ["{{workspace}}", "{{workspace}}/*"], fs-write = ["{{workspace}}", "{{workspace}}/*"], kernel = "shell" }}

[[add-ons]]
name = "approval"
path = "{approval}"
config = {{ mode = "smart" }}
"#,
        tools = add_ons.join("pi_tools.wasm").display(),
        approval = add_ons.join("approval.wasm").display(),
    )
}
