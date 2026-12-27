//! Checks a page URL before a request is paid for: only public web pages are sent, and local
//! addresses and credentials never leave this computer.

use std::net::{Ipv4Addr, Ipv6Addr};

use url::Host;

use crate::fetch::Error;

/// URLs longer than this are refused.
const MAX_LENGTH: usize = 8192;

/// The URL to send, normalized, or why it cannot be fetched.
pub(crate) fn check(input: &str) -> Result<String, Error> {
    let input = input.trim();
    // A refused URL is always shown without a user name or password.
    let refuse = |url: &str, reason| Error::InvalidUrl {
        url: crate::urls::shown(url),
        reason,
    };
    if input.chars().count() > MAX_LENGTH {
        let start: String = crate::urls::shown(input).chars().take(80).collect();
        return Err(refuse(
            &format!("{start}…"),
            "it is longer than 8,192 characters",
        ));
    }
    if crate::urls::host_may_have_non_ascii(input) {
        return Err(refuse(
            input,
            "its host has letters outside ASCII; give it in its xn-- (Punycode) form",
        ));
    }
    let Some(url) = crate::urls::parse(input) else {
        return Err(refuse(input, "it is not an absolute http or https URL"));
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Err(refuse(input, "it is not an absolute http or https URL"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        // As written, so that what may be the rest of a password is hidden too.
        return Err(refuse(input, "it contains a user name or password"));
    }
    let reason = match url.host() {
        None => Some("it is not an absolute http or https URL"),
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.').to_ascii_lowercase();
            if domain == "localhost" || domain.ends_with(".localhost") {
                Some("it points at this computer (localhost)")
            } else if LOCAL_SUFFIXES.iter().any(|suffix| domain.ends_with(suffix)) {
                Some("its domain is for a local network, which Oxylabs cannot reach")
            } else if !domain.contains('.') {
                Some("its host is a single name, not a public domain")
            } else {
                None
            }
        }
        Some(Host::Ipv4(ip)) => local_v4(ip).then_some(LOCAL),
        Some(Host::Ipv6(ip)) => local_v6(ip).then_some(LOCAL),
    };
    match reason {
        Some(reason) => Err(refuse(url.as_str(), reason)),
        None => Ok(url.into()),
    }
}

const LOCAL: &str = "it is a local or private address, which Oxylabs cannot reach";

/// Domain endings reserved for local networks.
const LOCAL_SUFFIXES: [&str; 4] = [".local", ".internal", ".lan", ".home.arpa"];

fn local_v4(ip: Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.octets()[0] == 0
        // Shared address space of carrier-grade NAT (100.64.0.0/10).
        || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64)
}

fn local_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return local_v4(v4);
    }
    let first = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        || first & 0xfe00 == 0xfc00 // unique local, fc00::/7
        || first & 0xffc0 == 0xfe80 // link-local, fe80::/10
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(url: &str) -> &'static str {
        match check(url) {
            Err(Error::InvalidUrl { reason, .. }) => reason,
            other => panic!("{url}: expected invalid_url, got {other:?}"),
        }
    }

    #[test]
    fn public_http_and_https_urls_pass_normalized() {
        assert_eq!(
            check("https://example.com").unwrap(),
            "https://example.com/"
        );
        assert_eq!(
            check("  http://Example.COM/a b?q=1#top\n").unwrap(),
            "http://example.com/a%20b?q=1#top"
        );
        assert_eq!(
            check("https://93.184.216.34/").unwrap(),
            "https://93.184.216.34/"
        );
        assert_eq!(
            check("https://[2606:2800:220:1::]/").unwrap(),
            "https://[2606:2800:220:1::]/"
        );
        assert_eq!(
            check("https://xn--bcher-kva.de/").unwrap(),
            "https://xn--bcher-kva.de/"
        );
    }

    #[test]
    fn relative_and_other_schemes_are_refused() {
        for url in [
            "example.com",
            "/page",
            "ftp://example.com/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
        ] {
            assert_eq!(
                reason(url),
                "it is not an absolute http or https URL",
                "{url}"
            );
        }
    }

    #[test]
    fn credentials_are_refused_and_not_echoed() {
        let error = check("https://user:hunter2@example.com/x").unwrap_err();
        let text = error.to_string();
        assert!(text.contains("user name or password"), "{text}");
        assert!(
            !text.contains("hunter2") && !text.contains("user:"),
            "{text}"
        );
        assert_eq!(
            reason("https://user@example.com/"),
            "it contains a user name or password"
        );
    }

    #[test]
    fn a_refused_url_never_shows_a_password_however_it_is_written() {
        let long = format!("https:///user:s3cret@example.com/{}", "a".repeat(9000));
        for url in [
            "https:///user:s3cret@example.com/",
            "https:////user:s3cret@example.com/",
            "HTTPS:///user:s3cret@example.com/",
            "http:///user:s3cret@192.168.1.1/",
            "https:/user:s3cret@example.com/",
            "https:user:s3cret@example.com/",
            "https:\\\\user:s3cret@example.com/",
            "https:///user:s3cret@/",
            "https://user:s3/cret@example.com/",
            "https://user:s3?cret@example.com/",
            "https://user:s3#cret@example.com/",
            "https://user:12/s3cret@example.com/",
            "https://user:s3@cret/x@example.com/",
            "https:///user:s3cret@ex\u{e4}mple.com/",
            "ftp://user:s3cret@example.com/",
            long.as_str(),
        ] {
            let text = check(url).unwrap_err().to_string();
            assert!(
                !text.contains("s3") && !text.contains("cret"),
                "{url}: {text}"
            );
        }
    }

    #[test]
    fn local_and_private_hosts_are_refused() {
        for url in [
            "http://localhost/",
            "http://LOCALHOST.:8080/",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://127.1/",
            "http://0x7f.1/",
            "http://10.0.0.5/",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://0.0.0.0/",
            "http://255.255.255.255/",
            "http://[::1]/",
            "http://[::]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[::ffff:127.0.0.1]/",
        ] {
            let why = reason(url);
            assert!(why == LOCAL || why.contains("localhost"), "{url}: {why}");
        }
    }

    #[test]
    fn single_label_hosts_are_refused() {
        assert_eq!(
            reason("http://intranet/"),
            "its host is a single name, not a public domain"
        );
    }

    #[test]
    fn non_ascii_hosts_are_refused_with_the_fix() {
        assert!(reason("https://bücher.de/").contains("xn--"));
        assert!(reason("https://user@bücher.de/").contains("xn--"));
        // Wherever the URL parser would find the host, written percent-encoded too.
        for url in [
            "https://B%C3%BCcher.de/",
            "https:Bücher.de/",
            "https:\\\\Bücher.de/",
            "file://Bü@ex.com/",
        ] {
            assert!(reason(url).contains("xn--"), "{url}");
        }
        // Non-ASCII in the path is fine.
        assert_eq!(
            check("https://example.com/bücher").unwrap(),
            "https://example.com/b%C3%BCcher"
        );
    }

    #[test]
    fn overlong_urls_are_refused() {
        let url = format!("https://example.com/{}", "a".repeat(8200));
        assert_eq!(reason(&url), "it is longer than 8,192 characters");
        assert!(check(&format!("https://example.com/{}", "a".repeat(8000))).is_ok());
    }
}
