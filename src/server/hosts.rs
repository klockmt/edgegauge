//! The `Host` header check: a page on another site can point its own name at this machine's
//! address (DNS rebinding), but it cannot make the browser send one of these names.

use std::net::{IpAddr, Ipv6Addr};

use axum::extract::Request;
use axum::http::header;

/// The names the server answers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedHosts {
    address: IpAddr,
    short_name: Option<String>,
}

impl AllowedHosts {
    /// The listen address, the machine's short host name and names under `.ts.net`; the localhost
    /// forms only when the address is a loopback one. The port is not checked.
    ///
    /// ```
    /// # use edgegauge::server::AllowedHosts;
    /// let hosts = AllowedHosts::new("127.0.0.1".parse().unwrap(), Some("phone.lan"));
    /// assert!(hosts.allows("localhost:8470") && hosts.allows("phone"));
    /// assert!(!hosts.allows("example.com"));
    /// ```
    pub fn new(address: IpAddr, hostname: Option<&str>) -> AllowedHosts {
        let short = |name: &str| name.trim().split('.').next().map(str::to_ascii_lowercase);
        AllowedHosts {
            address,
            short_name: hostname.and_then(short).filter(|name| !name.is_empty()),
        }
    }

    /// Whether this value of a `Host` header is one of the names.
    pub fn allows(&self, host: &str) -> bool {
        let Some(name) = without_port(host) else {
            return false;
        };
        let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
        let local = self.address.is_loopback();
        if let Ok(ip) = name.parse::<IpAddr>() {
            return ip == self.address || (local && ip.is_loopback());
        }
        let own = self.short_name.as_ref() == Some(&name);
        own || is_tailnet_name(&name) || (local && name == "localhost")
    }

    /// One `Host` header with an allowed name, and the same for the name in an absolute URL.
    pub(super) fn accepts(&self, request: &Request) -> bool {
        let mut headers = request.headers().get_all(header::HOST).iter();
        let (Some(host), None) = (headers.next(), headers.next()) else {
            return false;
        };
        let in_url = request.uri().authority();
        host.to_str().is_ok_and(|h| self.allows(h))
            && in_url.is_none_or(|a| self.allows(a.as_str()))
    }
}

/// `name`, `name:port`, `[v6]` or `[v6]:port` without the port.
fn without_port(host: &str) -> Option<&str> {
    let (name, port) = match host.strip_prefix('[') {
        Some(rest) => {
            let (name, after) = rest.split_once(']')?;
            name.parse::<Ipv6Addr>().ok()?;
            match after {
                "" => (name, None),
                _ => (name, Some(after.strip_prefix(':')?)),
            }
        }
        None => match host.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (host, None),
        },
    };
    port.is_none_or(|p| p.parse::<u16>().is_ok())
        .then_some(name)
}

fn is_tailnet_name(name: &str) -> bool {
    let label = |l: &str| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    name.strip_suffix(".ts.net")
        .is_some_and(|rest| rest.split('.').all(label))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(address: &str) -> AllowedHosts {
        AllowedHosts::new(address.parse().unwrap(), Some("Moto.example"))
    }

    #[test]
    fn allows_the_names_of_the_machine() {
        let tailnet = hosts("100.64.0.7");
        for host in [
            "100.64.0.7",
            "100.64.0.7:8470",
            "moto",
            "MOTO:1",
            "moto.tail1.ts.net.",
        ] {
            assert!(tailnet.allows(host), "{host}");
        }
        assert!(hosts("fd7a::1").allows("[fd7a:0::1]:8470"));
    }

    #[test]
    fn allows_localhost_only_when_bound_to_loopback() {
        for host in ["localhost", "127.0.0.1", "[::1]:8470"] {
            assert!(hosts("127.0.0.1").allows(host), "{host}");
            assert!(!hosts("100.64.0.7").allows(host), "{host}");
        }
    }

    #[test]
    fn refuses_other_and_malformed_names() {
        let tailnet = hosts("100.64.0.7");
        let bad = [
            "",
            "example.com",
            "moto.example",
            "ts.net",
            ".ts.net",
            "a..ts.net",
            "evil.com/.ts.net",
            "x.ts.net.evil.com",
            "100.64.0.8",
            "moto:x",
            "moto:1:2",
            "[moto]",
            "[fd7a::1",
            "[::1]8470",
            "::1",
        ];
        for host in bad {
            assert!(!tailnet.allows(host), "{host:?}");
        }
    }

    #[test]
    fn takes_exactly_one_host_header_that_matches_the_url() {
        let request = |uri: &str, names: &[&str]| {
            let mut builder = Request::builder().uri(uri);
            for name in names {
                builder = builder.header(header::HOST, *name);
            }
            builder.body(axum::body::Body::empty()).unwrap()
        };
        let tailnet = hosts("100.64.0.7");
        assert!(tailnet.accepts(&request("/", &["moto"])));
        assert!(!tailnet.accepts(&request("/", &[])));
        assert!(!tailnet.accepts(&request("/", &["moto", "moto"])));
        assert!(!tailnet.accepts(&request("http://evil.com/", &["moto"])));
    }

    #[test]
    fn ignores_an_empty_host_name() {
        let none = AllowedHosts::new("100.64.0.7".parse().unwrap(), Some("\n"));
        assert!(!none.allows(""));
    }
}
