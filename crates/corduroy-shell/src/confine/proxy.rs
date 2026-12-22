//! The proxy a confined shell's connections go through: it holds them to the host names
//! listed for the shell.
//!
//! The operating system can hold a process to a port and not to a host name, so a confined
//! shell may open a connection to this proxy alone, on loopback, and is told of it through
//! the variables programs read for a proxy (`HTTPS_PROXY` and the rest). The proxy takes an
//! HTTP `CONNECT` (what HTTPS goes through) or a plain HTTP request naming its host, and
//! makes the connection only for a host name the list allows. What it refuses is kept, so
//! the person can see what else was wanted.

use std::io::{self, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use corduroy_core::Pattern;

/// The most a request's head may hold before the proxy gives up on it.
const MOST_HEAD: usize = 16 * 1024;

/// How long the proxy waits for a request's head.
const HEAD_WAIT: Duration = Duration::from_secs(30);

/// A proxy on loopback that connects only to the host names it was given.
#[derive(Debug)]
pub(super) struct Proxy {
    port: u16,
    refused: Arc<Mutex<Vec<String>>>,
}

impl Proxy {
    /// Start a proxy on a port of loopback the system chooses, allowing `hosts` (each a
    /// host name or a pattern over them, as an `http` grant's are).
    pub(super) fn start(hosts: Vec<String>) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let refused = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&refused);
        let hosts: Arc<[Pattern]> = hosts.into_iter().map(Pattern::new).collect();
        thread::Builder::new()
            .name("corduroy-confine-proxy".to_owned())
            .spawn(move || {
                for client in listener.incoming().map_while(Result::ok) {
                    let (hosts, refused) = (Arc::clone(&hosts), Arc::clone(&kept));
                    drop(thread::spawn(move || serve(client, &hosts, &refused)));
                }
            })?;
        Ok(Self { port, refused })
    }

    /// The port it listens on, on `127.0.0.1`.
    pub(super) const fn port(&self) -> u16 {
        self.port
    }

    /// The host names it refused, oldest first, each once.
    pub(super) fn refused(&self) -> Vec<String> {
        self.refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Serve one client: read what it asks for, and connect it if the host is allowed.
fn serve(mut client: TcpStream, hosts: &[Pattern], refused: &Mutex<Vec<String>>) {
    let Ok(head) = read_head(&mut client) else {
        return;
    };
    let Some(asked) = Asked::read(&head) else {
        drop(client.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"));
        return;
    };
    if !hosts
        .iter()
        .any(|allowed| allowed.matches_host(&asked.host))
    {
        let mut refused = refused.lock().unwrap_or_else(PoisonError::into_inner);
        if !refused.contains(&asked.host) {
            refused.push(asked.host.clone());
        }
        drop(refused);
        let said = format!(
            "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{}",
            refusal(&asked.host).len(),
            refusal(&asked.host)
        );
        drop(client.write_all(said.as_bytes()));
        return;
    }
    let Ok(mut upstream) = TcpStream::connect((asked.host.as_str(), asked.port)) else {
        drop(client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n"));
        return;
    };
    let begun = if asked.tunnel {
        client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
    } else {
        upstream.write_all(&head)
    };
    if begun.is_ok() {
        drop(client.set_read_timeout(None));
        pipe(client, upstream);
    }
}

/// What the proxy says to a request for `host`, which the list does not allow.
fn refusal(host: &str) -> String {
    format!("corduroy: the shell may not reach `{host}`; it is not among the shell's host names\n")
}

/// Copy each way between `client` and `upstream` until both are done.
fn pipe(client: TcpStream, upstream: TcpStream) {
    let (Ok(mut client_in), Ok(mut upstream_in)) = (client.try_clone(), upstream.try_clone())
    else {
        return;
    };
    let (mut client_out, mut upstream_out) = (client, upstream);
    let up = thread::spawn(move || {
        drop(io::copy(&mut client_in, &mut upstream_out));
        drop(upstream_out.shutdown(Shutdown::Write));
    });
    drop(io::copy(&mut upstream_in, &mut client_out));
    drop(client_out.shutdown(Shutdown::Write));
    drop(up.join());
}

/// Read a request's head: up to and including the blank line after its headers, and what
/// came with it in the same reads.
fn read_head(client: &mut TcpStream) -> io::Result<Vec<u8>> {
    client.set_read_timeout(Some(HEAD_WAIT))?;
    let mut head = Vec::new();
    let mut chunk = [0_u8; 2048];
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        if head.len() > MOST_HEAD {
            return Err(io::Error::other("the request's head is too long"));
        }
        let read = client.read(&mut chunk)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        head.extend(chunk.get(..read).unwrap_or_default());
    }
    Ok(head)
}

/// Where a request asks to go.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    host: String,
    port: u16,
    /// Whether it is a `CONNECT`, a tunnel, rather than a request to pass on as it is.
    tunnel: bool,
}

impl Asked {
    /// Read the host and port from a request's first line: `CONNECT host:port`, or a
    /// method with an absolute `http://` target.
    fn read(head: &[u8]) -> Option<Self> {
        let line = head.split(|byte| *byte == b'\n').next()?;
        let line = std::str::from_utf8(line).ok()?.trim_end();
        let mut words = line.split(' ');
        let (method, target) = (words.next()?, words.next()?);
        if method.eq_ignore_ascii_case("CONNECT") {
            let (host, port) = host_and_port(target, 443)?;
            return Some(Self {
                host,
                port,
                tunnel: true,
            });
        }
        let rest = target.strip_prefix("http://")?;
        let authority = rest.split('/').next()?;
        let (host, port) = host_and_port(authority, 80)?;
        Some(Self {
            host,
            port,
            tunnel: false,
        })
    }
}

/// A host name and port from `authority`, the port `default` where none is given. A host
/// name is kept in lower case, as it is compared.
fn host_and_port(authority: &str, default: u16) -> Option<(String, u16)> {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || host.starts_with('[') => {
            (host, port.parse().ok()?)
        }
        _ => (authority, default),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then(|| (host.to_ascii_lowercase(), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_says_where_it_goes() {
        let asked = |line: &str| Asked::read(format!("{line}\r\n\r\n").as_bytes());
        assert_eq!(
            asked("CONNECT Example.org:8443 HTTP/1.1"),
            Some(Asked {
                host: "example.org".to_owned(),
                port: 8443,
                tunnel: true
            })
        );
        assert_eq!(
            asked("GET http://example.org/a/b HTTP/1.1"),
            Some(Asked {
                host: "example.org".to_owned(),
                port: 80,
                tunnel: false
            })
        );
        assert_eq!(asked("GET /a HTTP/1.1"), None);
        assert_eq!(asked("CONNECT :80 HTTP/1.1"), None);
    }

    #[test]
    fn a_host_not_listed_is_refused_and_kept() {
        let proxy = Proxy::start(vec!["*.allowed.test".to_owned()]).unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", proxy.port())).unwrap();
        client
            .write_all(b"CONNECT elsewhere.test:443 HTTP/1.1\r\nHost: elsewhere.test\r\n\r\n")
            .unwrap();
        let mut said = String::new();
        client.read_to_string(&mut said).unwrap();
        assert!(said.starts_with("HTTP/1.1 403"), "{said}");
        assert_eq!(proxy.refused(), ["elsewhere.test"]);
    }

    #[test]
    fn a_host_listed_is_reached() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"hello").unwrap();
        });
        let proxy = Proxy::start(vec!["127.0.0.1".to_owned()]).unwrap();
        let mut client = TcpStream::connect(("127.0.0.1", proxy.port())).unwrap();
        client
            .write_all(format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n").as_bytes())
            .unwrap();
        let mut said = String::new();
        client.read_to_string(&mut said).unwrap();
        served.join().unwrap();
        assert!(said.starts_with("HTTP/1.1 200"), "{said}");
        assert!(said.ends_with("hello"), "{said}");
        assert_eq!(proxy.refused().len(), 0);
    }
}
