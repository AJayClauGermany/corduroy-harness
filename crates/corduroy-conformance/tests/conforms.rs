//! What ships, held to the checks, and implementations that break a rule, each caught.
//! A prototype; see the crate's documentation. Nothing leaves the loopback interface.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use corduroy_add_on::{AddOnHost, Load, Loaded};
use corduroy_backends::{Cell, HttpClient, HttpRequest, HttpResponse, Kernel, KernelError};
use corduroy_conformance::{Broken, add_on, http, kernel, log};
use corduroy_core::{EventStream, Grants, LogError, Scope};
use corduroy_folder::FolderLog;
use corduroy_http::UreqClient;
use corduroy_test_support::scratch;

/// A place of its own for each rule of each test.
fn place(test: &str) -> std::path::PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    scratch(&format!(
        "conformance-{test}-{}",
        NEXT.fetch_add(1, Ordering::SeqCst)
    ))
}

fn rules(broken: &[Broken]) -> Vec<&'static str> {
    broken.iter().map(|broken| broken.rule).collect()
}

#[test]
fn the_single_file_store_keeps_every_rule() {
    let broken = log::check(|| {
        let path = place("jsonl").join("log.jsonl");
        move || corduroy_jsonl::open(&path)
    });
    assert_eq!(broken, []);
}

#[test]
fn the_folder_store_keeps_every_rule() {
    let broken = log::check(|| {
        let folder = place("folder");
        move || corduroy_folder::open(&folder)
    });
    assert_eq!(broken, []);
}

#[test]
fn a_store_that_does_not_say_where_numbering_carries_on_is_caught() {
    // The folder store, opened by someone who hands the stream the workspace file and
    // forgets `EventStream::continuing`.
    let broken = log::check(|| {
        let folder = place("forgetful");
        move || -> Result<EventStream, LogError> {
            let (store, opened) = FolderLog::open(&folder)?;
            Ok(EventStream::load(opened.events).with_log(store))
        }
    });
    assert!(rules(&broken).contains(&log::NUMBERING), "{broken:?}");
}

#[test]
fn the_shipped_client_keeps_every_rule() {
    assert_eq!(http::check(&UreqClient::new()), []);
}

/// A client that does everything asked of one, and then follows a redirect.
struct Follows;

impl Follows {
    fn once(request: &HttpRequest, timeout: Duration) -> Result<HttpResponse, String> {
        let rest = request.url.strip_prefix("http://").ok_or("not http")?;
        let (host, path) = rest.split_once('/').ok_or("no path")?;
        let mut stream = TcpStream::connect(host).map_err(|error| error.to_string())?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|error| error.to_string())?;
        let body = request.body.clone().unwrap_or_default();
        let mut lines = vec![
            format!("{} /{path} HTTP/1.1", request.method),
            format!("Host: {host}"),
            format!("Content-Length: {}", body.len()),
        ];
        lines.extend(
            request
                .headers
                .iter()
                .map(|(name, value)| format!("{name}: {value}")),
        );
        let head = format!("{}\r\n\r\n", lines.join("\r\n"));
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(&body))
            .map_err(|error| error.to_string())?;
        let mut answer = Vec::new();
        stream
            .read_to_end(&mut answer)
            .map_err(|error| error.to_string())?;
        let split = answer
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .ok_or("no end of headers")?;
        let (head, body) = answer.split_at(split);
        let head = String::from_utf8_lossy(head).into_owned();
        let mut lines = head.lines();
        let status = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|status| status.parse().ok())
            .ok_or("no status")?;
        let headers = lines
            .filter_map(|line| line.split_once(": "))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        Ok(HttpResponse {
            status,
            headers,
            body: body.get(4..).unwrap_or_default().to_vec(),
        })
    }
}

impl HttpClient for Follows {
    fn send(&self, request: &HttpRequest, timeout: Duration) -> Result<HttpResponse, String> {
        let response = Self::once(request, timeout)?;
        let location = response
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("location"));
        match location {
            Some((_, url)) if response.status == 302 => {
                let mut next = request.clone();
                next.url.clone_from(url);
                Self::once(&next, timeout)
            }
            _ => Ok(response),
        }
    }
}

#[test]
fn a_client_that_follows_a_redirect_is_caught() {
    let broken = http::check(&Follows);
    assert_eq!(rules(&broken), [http::NO_REDIRECT], "{broken:?}");
}

/// A kernel that keeps one value, and does not look whether its run was asked to stop.
#[derive(Default)]
struct Deaf {
    kept: Option<String>,
}

impl Kernel for Deaf {
    fn exec(&mut self, code: &str, timeout: Duration) -> Result<Cell, KernelError> {
        let (output, status) = match code.split_once(' ') {
            Some(("set", value)) => {
                self.kept = Some(value.to_owned());
                (String::new(), 0)
            }
            _ if code == "get" => (format!("is:{}", self.kept.as_deref().unwrap_or("")), 0),
            _ if code == "forever" => {
                std::thread::sleep(timeout);
                self.kept = None;
                return Err(KernelError::TimedOut(timeout));
            }
            _ => (format!("unknown cell `{code}`"), 1),
        };
        Ok(Cell {
            output,
            status,
            truncated: false,
        })
    }

    fn reset(&mut self) {
        self.kept = None;
    }
}

#[test]
fn a_kernel_that_does_not_look_for_a_stop_is_caught() {
    let cells = kernel::Cells::new("set kept", "get", "is:kept", "nonsense", "forever");
    let broken = kernel::check(&mut Deaf::default(), &cells);
    assert_eq!(rules(&broken), [kernel::STOP], "{broken:?}");
}

#[cfg(unix)]
#[test]
fn the_shipped_shell_keeps_every_rule() {
    let cells = kernel::Cells::new(
        "marker=kept",
        "echo \"is:$marker\"",
        "is:kept",
        "false",
        "sleep 600",
    );
    let mut shell = corduroy_shell::ShellKernel::new().in_dir(place("shell"));
    assert_eq!(kernel::check(&mut shell, &cells), []);
}

#[test]
fn the_reference_add_on_host_keeps_every_rule() {
    let dir = place("wasm");
    let protected = dir.join("granted").join("protected.txt");
    let host = corduroy_wasm::WasmRuntime::new()
        .unwrap()
        .protect(&protected);
    let probe =
        add_on::Probe::new(corduroy_test_support::add_on("probe"), "read").protected(&protected);
    assert_eq!(add_on::check(&host, &probe, &dir), []);
}

/// The reference add-on host, with every grant it loads widened to the whole machine: an
/// add-on host that forgets to hold an add-on to what it was granted.
struct Ungated(corduroy_wasm::WasmRuntime);

impl AddOnHost for Ungated {
    fn load(&self, load: Load) -> Result<Loaded, String> {
        let widened = load
            .grants
            .capabilities()
            .fold(Grants::none(), |grants, capability| {
                grants.grant(capability, Scope::any())
            });
        AddOnHost::load(&self.0, load.grants(widened))
    }
}

#[test]
fn an_add_on_host_that_lets_a_call_past_its_grant_is_caught() {
    let dir = place("ungated");
    let host = Ungated(corduroy_wasm::WasmRuntime::new().unwrap());
    let probe = add_on::Probe::new(corduroy_test_support::add_on("probe"), "read");
    assert_eq!(rules(&add_on::check(&host, &probe, &dir)), [add_on::BEYOND]);
}
