//! The rules of a client behind the `http` capability: [`HttpClient`].
//!
//! The check serves a few paths on the loopback interface and sends the client to them.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use corduroy_backends::{HttpClient, HttpRequest, HttpResponse};

use crate::{Broken, hold, note};

/// A redirect is a response like any other: it is returned, and never followed.
pub const NO_REDIRECT: &str = "a redirect is returned and not followed";
/// The request is sent as it was given: its method, its headers and its body.
pub const AS_GIVEN: &str = "the request is sent as given: method, headers and body";
/// A response with an error status is a response, with its body, and not an error.
pub const ERROR_STATUS: &str = "a response with an error status is a response, not an error";
/// The client stops waiting at the timeout it was given.
pub const TIMEOUT: &str = "it stops waiting at the timeout";

/// Every rule [`check`] holds a client to.
pub const RULES: [&str; 4] = [NO_REDIRECT, AS_GIVEN, ERROR_STATUS, TIMEOUT];

/// How long the check lets a client take over the timeout it was given.
const GRACE: Duration = Duration::from_secs(3);

/// Check `client`, and return the rules it broke: none, if it keeps them all.
pub fn check(client: &dyn HttpClient) -> Vec<Broken> {
    let server = match Server::start() {
        Ok(server) => server,
        Err(error) => {
            return vec![Broken {
                rule: NO_REDIRECT,
                found: format!("the check could not listen on the loopback interface: {error}"),
            }];
        }
    };
    let mut broken = Vec::new();
    note(&mut broken, NO_REDIRECT, no_redirect(client, &server));
    note(&mut broken, AS_GIVEN, as_given(client, &server));
    note(&mut broken, ERROR_STATUS, error_status(client, &server));
    note(&mut broken, TIMEOUT, timeout(client, &server));
    broken
}

/// What the check serves, and the paths it was asked for.
struct Server {
    address: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&asked);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let seen = Arc::clone(&seen);
                thread::spawn(move || answer(stream, address, &seen));
            }
        });
        Ok(Self { address, asked })
    }

    fn get(&self, path: &str) -> HttpRequest {
        HttpRequest {
            method: "GET".to_owned(),
            url: format!("http://{}{path}", self.address),
            headers: Vec::new(),
            body: None,
        }
    }

    fn asked(&self, path: &str) -> bool {
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|asked| asked == path)
    }
}

/// Read one request off `stream` and answer it by its path.
fn answer(mut stream: TcpStream, address: SocketAddr, seen: &Mutex<Vec<String>>) {
    let Ok(reading) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reading);
    let mut head = String::new();
    let mut length = 0;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        head.push_str(&lower);
        line.clear();
    }
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let path = head
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(path.clone());
    let (status, extra, content) = match path.as_str() {
        "/redirect" => (
            "302 Found",
            format!("Location: http://{address}/followed\r\n"),
            Vec::new(),
        ),
        "/missing" => ("404 Not Found", String::new(), b"nothing here".to_vec()),
        "/silent" => {
            // Held open and never answered, for longer than any check waits.
            thread::sleep(Duration::from_secs(30));
            return;
        }
        _ => {
            let mut echoed = head.into_bytes();
            echoed.extend_from_slice(&body);
            ("200 OK", "X-Conformance: yes\r\n".to_owned(), echoed)
        }
    };
    let head = format!(
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    );
    drop(
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(&content)),
    );
}

fn header<'response>(response: &'response HttpResponse, name: &str) -> Option<&'response str> {
    response
        .headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn no_redirect(client: &dyn HttpClient, server: &Server) -> Result<(), String> {
    let response = client.send(&server.get("/redirect"), GRACE)?;
    hold(!server.asked("/followed"), || {
        "it asked for the page the redirect named".to_owned()
    })?;
    hold(response.status == 302, || {
        format!("a 302 was returned as status {}", response.status)
    })?;
    hold(header(&response, "location").is_some(), || {
        "the redirect's `Location` header was not returned".to_owned()
    })
}

fn as_given(client: &dyn HttpClient, server: &Server) -> Result<(), String> {
    let request = HttpRequest {
        method: "POST".to_owned(),
        url: format!("http://{}/echo?x=1", server.address),
        headers: vec![("X-One".to_owned(), "first".to_owned())],
        body: Some(b"the body".to_vec()),
    };
    let response = client.send(&request, GRACE)?;
    let echoed = String::from_utf8_lossy(&response.body).into_owned();
    for expected in ["post /echo?x=1", "x-one: first"] {
        hold(echoed.contains(expected), || {
            format!("the server was not sent `{expected}`, but: {echoed}")
        })?;
    }
    hold(echoed.ends_with("the body"), || {
        format!("the server was not sent the body, but: {echoed}")
    })?;
    hold(header(&response, "x-conformance") == Some("yes"), || {
        "a header of the response was not returned".to_owned()
    })
}

fn error_status(client: &dyn HttpClient, server: &Server) -> Result<(), String> {
    let response = client
        .send(&server.get("/missing"), GRACE)
        .map_err(|error| format!("a 404 was returned as the error `{error}`"))?;
    hold(
        response.status == 404 && response.body == b"nothing here",
        || {
            format!(
                "a 404 saying `nothing here` was returned as {} saying `{}`",
                response.status,
                String::from_utf8_lossy(&response.body)
            )
        },
    )
}

fn timeout(client: &dyn HttpClient, server: &Server) -> Result<(), String> {
    let wait = Duration::from_millis(300);
    let began = Instant::now();
    let response = client.send(&server.get("/silent"), wait);
    let took = began.elapsed();
    hold(response.is_err(), || {
        "a server that never answered was given a response".to_owned()
    })?;
    hold(took < wait + GRACE, || {
        format!("told to wait {wait:?}, it waited {took:?}")
    })
}
