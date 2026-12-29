use inv_core::{ApiError, ApiResult};
use std::net::Ipv6Addr;
use url::{Host, Url};

/// A server address in the one form that is stored: scheme, host, port, no trailing slash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub url: String,
    pub is_private: bool,
}

/// Adds `https://` when the scheme is missing, or `http://` on the shop's own network.
/// Plain HTTP over the internet is refused: it would expose the token and all sales.
pub fn parse(input: &str) -> ApiResult<Address> {
    let input = input.trim();
    if input.is_empty() {
        return Err(ApiError::invalid("url", "Enter the server's address."));
    }
    let bad = || ApiError::invalid("url", "That address is not valid. It should look like https://shop.example.com or 192.168.1.10:4780.");
    let has_scheme = input.contains("://");
    let text = if has_scheme { input.to_owned() } else { format!("http://{input}") };
    let mut url = Url::parse(&text).map_err(|_| bad())?;
    let is_private = is_private(&url.host().ok_or_else(bad)?);
    if !has_scheme && !is_private {
        // Parsed again because changing the scheme in place would keep a wrong default port.
        url = Url::parse(&format!("https://{input}")).map_err(|_| bad())?;
    }
    match url.scheme() {
        "https" => {}
        "http" if is_private => {}
        "http" => {
            return Err(ApiError::invalid(
                "url",
                "This address is on the internet, so it must start with https://. Plain http:// would let others read your sales.",
            ))
        }
        _ => return Err(bad()),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad());
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(Address { url: url.as_str().trim_end_matches('/').to_owned(), is_private })
}

fn is_private(host: &Host<&str>) -> bool {
    match host {
        Host::Ipv4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Host::Ipv6(ip) => is_private_v6(ip),
        Host::Domain(name) => {
            let name = name.trim_end_matches('.');
            // A name without a dot is another PC on the network.
            !name.contains('.')
                || [".local", ".lan", ".localhost", ".internal", ".home.arpa"].iter().any(|end| name.ends_with(end))
        }
    }
}

fn is_private_v6(ip: &Ipv6Addr) -> bool {
    match ip.to_ipv4_mapped() {
        Some(v4) => is_private(&Host::Ipv4(v4)),
        None => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_addresses() {
        for (input, url) in [
            (" shop.example.com/ ", "https://shop.example.com"),
            ("shop.example.com:8443", "https://shop.example.com:8443"),
            ("shop.example.com:80", "https://shop.example.com:80"),
            ("https://shop.example.com/inv//", "https://shop.example.com/inv"),
            ("HTTPS://Shop.Example.com?x=1#y", "https://shop.example.com"),
            ("192.168.1.10:4780", "http://192.168.1.10:4780"),
            ("http://10.0.0.1:4780/", "http://10.0.0.1:4780"),
            ("172.16.0.1", "http://172.16.0.1"),
            ("localhost:4780", "http://localhost:4780"),
            ("backroom-pc:4780", "http://backroom-pc:4780"),
            ("till.local", "http://till.local"),
            ("[::1]:4780", "http://[::1]:4780"),
            ("https://192.168.1.10", "https://192.168.1.10"),
        ] {
            assert_eq!(parse(input).unwrap().url, url, "{input}");
        }
    }

    #[test]
    fn refuses_plain_http_on_the_internet() {
        for input in ["http://shop.example.com", "http://8.8.8.8:4780", "http://172.32.0.1", "http://[2001:db8::1]", "http://[::ffff:8.8.8.8]"] {
            let e = parse(input).unwrap_err();
            assert_eq!(e.field.as_deref(), Some("url"));
            assert!(e.message.contains("https://"), "{input}");
        }
        assert!(parse("8.8.8.8").unwrap().url.starts_with("https://"));
    }

    #[test]
    fn rejects_nonsense() {
        for input in ["", "  ", "ftp://10.0.0.1", "http://", "a b", "https://user:pw@shop.example.com", "10.0.0.1:99999"] {
            assert_eq!(parse(input).unwrap_err().field.as_deref(), Some("url"), "{input}");
        }
    }
}
