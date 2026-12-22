//! Secrets: credentials plugins may use without seeing.
//!
//! A secret is registered by name in the [`Secrets`] registry, which the host provides under the
//! name [`SECRETS`]. Extensions (a keyring, an environment variable, a vault client)
//! register them; an add-on granted the `secret` capability gets only an
//! opaque handle, which host functions such as `http` write into a request. The value never
//! enters the event stream: what is recorded is that the secret was used, by name.
//!
//! **A secret may list the host names it goes to.** That a secret lists them, and that one
//! listing none goes nowhere, is decided; the form is not (B9 in `docs/open-questions.md`),
//! and what is here is a prototype of one: [`Secret::hosts`], a scope over host names as an
//! `http` grant is, checked by whatever writes a value into a request
//! ([`Secrets::may_go`]). Until the form is chosen a secret that says nothing is sent as
//! before, wherever the grants of what uses it reach. `docs/prototypes.md` says what this
//! is for and what it has found.
//!
//! **A secret goes over HTTPS**, listed or not, and over plain HTTP only to this machine; to a
//! port other than HTTPS's own only where it names that port.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::sync::Arc;
use corduroy_core::pattern::{port_of, split_port};
use corduroy_core::{Registry, Scope};
use core::net::{IpAddr, Ipv6Addr};
use core::ops::Deref;

/// Name under which the host provides the [`Secrets`] registry.
pub const SECRETS: &str = "secrets";

/// The registry of every secret, by name.
#[derive(Debug, Default)]
pub struct Secrets(Arc<Registry<dyn Secret>>);

impl Secrets {
    /// No secrets.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Deref for Secrets {
    type Target = Arc<Registry<dyn Secret>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// Something that yields a credential when the host needs it.
pub trait Secret: Send + Sync {
    /// The credential's current value.
    ///
    /// # Errors
    ///
    /// Returns why the value could not be had, without the value.
    fn reveal(&self) -> Result<String, String>;

    /// The host names this credential may be sent to, if it says: a scope over host names in
    /// lowercase, each with a port where it is not HTTPS's own (`example.org:8443`). `None`, the default, is a secret that does not say.
    ///
    /// A prototype (see [the module](self)): a secret that does not say is sent as it was
    /// before there was this method, and is to go nowhere once the form is settled.
    fn hosts(&self) -> Option<Scope> {
        None
    }
}

/// A secret held to the host names it lists: `secret`, going only to `hosts`.
///
/// # Example
///
/// ```
/// use std::sync::Arc;
/// use corduroy_backends::{Secret, Secrets, secret};
/// use corduroy_core::Scope;
///
/// let key: Arc<dyn Secret> = Arc::new(|| Ok("s3cret".to_owned()));
/// let secrets = Secrets::new();
/// secrets.insert("key", secret::to_hosts(key, Scope::none().allow("api.example.com")))?;
///
/// assert!(secrets.may_go("key", "https://api.example.com").is_ok());
/// assert!(secrets.may_go("key", "https://elsewhere.example").is_err());
/// # Ok::<(), corduroy_core::Duplicate>(())
/// ```
#[must_use]
pub fn to_hosts(secret: Arc<dyn Secret>, hosts: Scope) -> Arc<dyn Secret> {
    Arc::new(ToHosts { secret, hosts })
}

/// See [`to_hosts`].
struct ToHosts {
    secret: Arc<dyn Secret>,
    hosts: Scope,
}

impl Secret for ToHosts {
    fn reveal(&self) -> Result<String, String> {
        self.secret.reveal()
    }

    fn hosts(&self) -> Option<Scope> {
        Some(self.hosts.clone())
    }
}

/// Where a request goes, as far as a secret in it is concerned.
struct Destination {
    /// Whether it goes over HTTPS.
    https: bool,
    /// The host name, in lowercase, an IPv6 address without its brackets.
    host: String,
    /// The port, the scheme's own where the URL names none.
    port: u16,
}

impl Destination {
    /// Where a request to `url` goes, or why that cannot be told. The reason does not repeat
    /// the URL, which may hold a password.
    fn of(url: &str) -> Result<Self, &'static str> {
        let (scheme, rest) = url
            .split_once("://")
            .ok_or("the request's address is no absolute URL")?;
        let https = scheme.eq_ignore_ascii_case("https");
        if !https && !scheme.eq_ignore_ascii_case("http") {
            return Err("the request's address is no `http` or `https` URL");
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        // A client reads a `\` as `/`, drops a tab, decodes a `%` and maps other alphabets, so
        // the host name it finds could be another than the one checked here.
        let odd = |character: char| !character.is_ascii_graphic() || "\\@%".contains(character);
        if authority.contains(odd) {
            return Err("the request's address holds more than a plain host name and a port");
        }
        let (host, port) = split_port(authority);
        // In brackets it is an IPv6 address, written here as it is always written.
        let host = if authority.starts_with('[') {
            host.parse::<Ipv6Addr>()
                .map(|address| address.to_string())
                .ok()
        } else {
            (!host.is_empty() && !host.contains([':', '[', ']'])).then(|| host.to_ascii_lowercase())
        };
        let port = match port {
            None | Some("") => Some(if https { 443 } else { 80 }),
            Some(port) => port_of(port),
        };
        match (host, port) {
            (Some(host), Some(port)) => Ok(Self { https, host, port }),
            _ => Err("the request's address names no host, or a port that is none"),
        }
    }

    /// Whether it is this machine: `localhost`, or an address of the loopback interface.
    fn is_this_machine(&self) -> bool {
        self.host == "localhost"
            || self
                .host
                .parse::<IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    }

    /// Whether its port need not be named: the one HTTPS has unless told otherwise, or any
    /// of this machine's, where a server is on whatever port it was given.
    fn is_usual(&self) -> bool {
        self.is_this_machine() || (self.https && self.port == 443)
    }

    /// The host name and port, as an entry of a secret's names them.
    fn named(&self) -> String {
        let Self { host, port, .. } = self;
        if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        }
    }
}

impl<F> Secret for F
where
    F: Fn() -> Result<String, String> + Send + Sync,
{
    fn reveal(&self) -> Result<String, String> {
        self()
    }
}

impl Secrets {
    /// The value of the secret registered as `name`.
    ///
    /// # Errors
    ///
    /// Returns why there is no value: no such secret, or whatever [`Secret::reveal`] returns.
    pub fn reveal(&self, name: &str) -> Result<String, String> {
        self.get(name)
            .ok_or_else(|| format!("no secret is registered as `{name}`"))?
            .reveal()
    }

    /// Whether the secret registered as `name` may be written into a request to `url`.
    /// Whatever writes a secret's value into a request asks this first, with the URL the
    /// request goes to.
    ///
    /// * It goes over HTTPS, and over plain HTTP only to this machine (`localhost`, or a
    ///   loopback address). This holds for every secret.
    /// * Where it lists host names ([`hosts`](Secret::hosts)), the URL's is one of them, and its
    ///   port is named there too (`example.org:8443`), unless it is HTTPS's own or the host is
    ///   this machine.
    ///
    /// # Errors
    ///
    /// Returns why not: no such secret, a URL whose host name cannot be told for certain, or
    /// one of the above.
    pub fn may_go(&self, name: &str, url: &str) -> Result<(), String> {
        let secret = self
            .get(name)
            .ok_or_else(|| format!("no secret is registered as `{name}`"))?;
        let to =
            Destination::of(url).map_err(|why| format!("secret `{name}` cannot be sent: {why}"))?;
        if !to.https && !to.is_this_machine() {
            return Err(format!(
                "secret `{name}` goes over HTTPS alone, and the request to `{}` is plain HTTP, \
                 which carries a secret only to this machine",
                to.host
            ));
        }
        let Some(hosts) = secret.hosts() else {
            return Ok(());
        };
        if hosts.permits_address(&to.host, to.port, to.is_usual()) {
            return Ok(());
        }
        Err(if hosts.permits_address(&to.host, to.port, true) {
            format!(
                "secret `{name}` names `{}` without port {}: it is sent there once \
                 `{}` is among the hosts it may be sent to",
                to.host,
                to.port,
                to.named()
            )
        } else {
            format!(
                "secret `{name}` does not name `{}` among the hosts it may be sent to",
                to.host
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use alloc::borrow::ToOwned;

    use super::*;

    #[test]
    fn secrets_are_revealed_by_name() {
        let secrets = Secrets::new();
        let token: Arc<dyn Secret> = Arc::new(|| Ok("s3cret".to_owned()));
        secrets.insert("token", token).unwrap();

        assert_eq!(secrets.reveal("token").unwrap(), "s3cret");
        assert_eq!(
            secrets.reveal("other").unwrap_err(),
            "no secret is registered as `other`"
        );
    }

    #[test]
    fn a_secret_that_names_its_hosts_goes_to_no_other() {
        let secrets = Secrets::new();
        let token: Arc<dyn Secret> = Arc::new(|| Ok("s3cret".to_owned()));
        let hosts = Scope::none()
            .allow("api.example.com")
            .allow("*.example.org");
        secrets
            .insert("named", to_hosts(Arc::clone(&token), hosts))
            .unwrap();
        secrets
            .insert("nowhere", to_hosts(Arc::clone(&token), Scope::none()))
            .unwrap();
        secrets.insert("unsaid", token).unwrap();

        assert!(secrets.may_go("named", "https://api.example.com").is_ok());
        assert!(secrets.may_go("named", "https://API.Example.com").is_ok());
        assert!(secrets.may_go("named", "https://eu.example.org").is_ok());
        assert_eq!(
            secrets.may_go("named", "https://evil.example").unwrap_err(),
            "secret `named` does not name `evil.example` among the hosts it may be sent to"
        );
        // Naming none is not the same as not saying.
        assert!(
            secrets
                .may_go("nowhere", "https://api.example.com")
                .is_err()
        );
        assert!(secrets.may_go("unsaid", "https://anywhere.example").is_ok());
        assert!(
            secrets
                .may_go("missing", "https://api.example.com")
                .is_err()
        );
        assert_eq!(secrets.reveal("named").unwrap(), "s3cret");
    }

    /// A registry with a secret that lists `hosts`, `named`, and one that says nothing,
    /// `unsaid`.
    fn listing(hosts: &[&str]) -> Secrets {
        let secrets = Secrets::new();
        let token: Arc<dyn Secret> = Arc::new(|| Ok("s3cret".to_owned()));
        let hosts = hosts
            .iter()
            .fold(Scope::none(), |scope, host| scope.allow(*host));
        drop(secrets.insert("named", to_hosts(Arc::clone(&token), hosts)));
        drop(secrets.insert("unsaid", token));
        secrets
    }

    #[test]
    fn a_secret_goes_over_https_and_in_the_clear_only_to_this_machine() {
        let secrets = listing(&["*"]);
        for name in ["named", "unsaid"] {
            for url in [
                "https://api.example.com/v1",
                "HTTPS://API.example.com",
                "http://localhost:8080/v1",
                "http://127.0.0.1:9",
                "http://127.8.0.1",
                "http://[::1]:8080/x",
            ] {
                assert_eq!(secrets.may_go(name, url), Ok(()), "{url}");
            }
            for url in [
                "http://api.example.com/v1",
                "http://192.168.1.10:8080",
                "http://localhost.example.com",
                "http://[2001:db8::1]/",
            ] {
                let refused = secrets.may_go(name, url).unwrap_err();
                assert!(refused.contains("over HTTPS alone"), "{url}: {refused}");
            }
        }
    }

    #[test]
    fn a_port_other_than_https_own_has_to_be_named() {
        let secrets = listing(&["api.example.com", "own.example.com:8443", "127.0.0.1"]);
        for url in [
            "https://api.example.com",
            "https://api.example.com:443/",
            "https://api.example.com:/",
            "https://own.example.com:8443/v1",
            "http://127.0.0.1:41234",
        ] {
            assert_eq!(secrets.may_go("named", url), Ok(()), "{url}");
        }
        assert_eq!(
            secrets
                .may_go("named", "https://api.example.com:81")
                .unwrap_err(),
            "secret `named` names `api.example.com` without port 81: it is sent there once \
             `api.example.com:81` is among the hosts it may be sent to"
        );
        // The port named is the only one, and this machine still has to be listed.
        assert!(secrets.may_go("named", "https://own.example.com").is_err());
        assert!(secrets.may_go("named", "http://localhost:41234").is_err());
        // One that says nothing says nothing of a port either.
        assert!(
            secrets
                .may_go("unsaid", "https://api.example.com:81")
                .is_ok()
        );
    }

    #[test]
    fn an_address_that_could_be_read_two_ways_is_sent_no_secret() {
        let secrets = listing(&["*"]);
        for url in [
            "example.com/path",
            "ftp://example.com",
            "https:///path",
            "https://user:hunter2@example.com/",
            "https://evil.test\\.example.com/",
            "https://evil.test%2F.example.com/",
            "https://example.com\t.evil.test/",
            "https://example.com:0/",
            "https://example.com:x/",
            "https://[::1/",
            "https://::1/",
            "https://[example.com]/",
        ] {
            let refused = secrets.may_go("unsaid", url).unwrap_err();
            assert!(!refused.contains("hunter2"), "{refused}");
        }
    }
}
