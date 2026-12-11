//! Outbound HTTP for URLs a user gave us (T-095 shop import).
//!
//! Anything that fetches a user-supplied URL is a server-side request
//! forgery risk: `http://169.254.169.254/…`, `http://localhost:5432`, a
//! hostname that resolves to a private range, or a public URL that
//! redirects to one. [`Fetcher`] closes that off:
//!
//!   - only `http`/`https` URLs on the default ports (80/443);
//!   - every DNS answer is checked, including on each redirect hop
//!     (the check lives in the resolver reqwest uses for every
//!     connection), and loopback / private / link-local / CGNAT /
//!     multicast / unspecified / documentation addresses are refused;
//!   - URLs written with a literal IP are checked the same way;
//!   - at most 5 redirects, a 15s timeout, and a byte cap on every body
//!     (the body is read chunk by chunk and abandoned past the cap).
//!
//! Callers: `core::shop_import` (product feeds + product images), from
//! the studio preview handler and the import jobs.
//!
//! Tests use [`Fetcher::fixed`]: a URL → response map with no network,
//! so importer tests run offline and deterministically.

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

/// What a fetch returns: the final URL after redirects, the content
/// type (lower-cased, parameters stripped) and the body.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub url: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("not a web address we can fetch")]
    BadUrl,
    #[error("that address isn't reachable from here")]
    Blocked,
    #[error("the site answered {0}")]
    Status(u16),
    #[error("the response was too large")]
    TooLarge,
    #[error("couldn't reach the site: {0}")]
    Network(String),
}

#[derive(Clone)]
pub struct Fetcher {
    inner: Arc<Inner>,
}

enum Inner {
    Real(reqwest::Client),
    /// Test double: exact-URL lookup. Unknown URLs are a 404.
    Fixed(HashMap<String, (String, Vec<u8>)>),
}

impl Fetcher {
    /// The production client. Building it can't fail in practice (it
    /// only fails if the TLS backend can't initialise).
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .dns_resolver(Arc::new(PublicOnlyResolver))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 5 {
                    attempt.error("too many redirects")
                } else if url_allowed(attempt.url()).is_err() {
                    attempt.error("redirect to a blocked address")
                } else {
                    attempt.follow()
                }
            }))
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(5))
            .user_agent("WanderShopImport/1.0 (+https://wander.gallery)")
            .build()
            .expect("reqwest client builds with the rustls backend");
        Self {
            inner: Arc::new(Inner::Real(client)),
        }
    }

    /// Offline fetcher for tests: `url → (content_type, body)`.
    pub fn fixed(responses: HashMap<String, (String, Vec<u8>)>) -> Self {
        Self {
            inner: Arc::new(Inner::Fixed(responses)),
        }
    }

    /// GET `url`, refusing private destinations and bodies over
    /// `max_bytes`. Non-2xx answers are `FetchError::Status`.
    pub async fn get(&self, url: &str, max_bytes: usize) -> Result<Fetched, FetchError> {
        let parsed = url::Url::parse(url).map_err(|_| FetchError::BadUrl)?;
        url_allowed(&parsed)?;
        match &*self.inner {
            Inner::Fixed(map) => match map.get(parsed.as_str()).or_else(|| map.get(url)) {
                Some((ct, body)) if body.len() > max_bytes => {
                    let _ = ct;
                    Err(FetchError::TooLarge)
                }
                Some((ct, body)) => Ok(Fetched {
                    url: parsed.to_string(),
                    content_type: ct.clone(),
                    bytes: body.clone(),
                }),
                None => Err(FetchError::Status(404)),
            },
            Inner::Real(client) => {
                let mut resp = client
                    .get(parsed)
                    .header(
                        reqwest::header::ACCEPT,
                        "application/json, text/html;q=0.9, image/*;q=0.8, */*;q=0.5",
                    )
                    .send()
                    .await
                    .map_err(classify)?;
                let status = resp.status();
                if !status.is_success() {
                    return Err(FetchError::Status(status.as_u16()));
                }
                if let Some(len) = resp.content_length() {
                    if len as usize > max_bytes {
                        return Err(FetchError::TooLarge);
                    }
                }
                let final_url = resp.url().to_string();
                let content_type = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(|v| {
                        v.split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase()
                    })
                    .unwrap_or_default();
                let mut bytes = Vec::new();
                while let Some(chunk) = resp.chunk().await.map_err(classify)? {
                    if bytes.len() + chunk.len() > max_bytes {
                        return Err(FetchError::TooLarge);
                    }
                    bytes.extend_from_slice(&chunk);
                }
                Ok(Fetched {
                    url: final_url,
                    content_type,
                    bytes,
                })
            }
        }
    }
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new()
    }
}

fn classify(e: reqwest::Error) -> FetchError {
    // A resolver refusal surfaces as a connect error whose source chain
    // carries our message; report it as Blocked rather than a network
    // blip so the user isn't told to "try again".
    let mut src: Option<&dyn std::error::Error> = Some(&e);
    while let Some(s) = src {
        if s.to_string().contains(BLOCKED_MSG) {
            return FetchError::Blocked;
        }
        src = s.source();
    }
    if e.is_timeout() {
        return FetchError::Network("timed out".into());
    }
    FetchError::Network(e.without_url().to_string())
}

const BLOCKED_MSG: &str = "resolves to a non-public address";

/// Scheme, port and literal-IP checks. Hostnames are checked again at
/// resolve time by [`PublicOnlyResolver`].
pub fn url_allowed(url: &url::Url) -> Result<(), FetchError> {
    match url.scheme() {
        "http" | "https" => {}
        _ => return Err(FetchError::BadUrl),
    }
    if let Some(port) = url.port() {
        if port != 80 && port != 443 {
            return Err(FetchError::Blocked);
        }
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(FetchError::BadUrl);
    }
    match url.host() {
        None => Err(FetchError::BadUrl),
        Some(url::Host::Ipv4(ip)) if !is_public(IpAddr::V4(ip)) => Err(FetchError::Blocked),
        Some(url::Host::Ipv6(ip)) if !is_public(IpAddr::V6(ip)) => Err(FetchError::Blocked),
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            if d == "localhost"
                || d.ends_with(".localhost")
                || d.ends_with(".internal")
                || !d.contains('.')
            {
                Err(FetchError::Blocked)
            } else {
                Ok(())
            }
        }
        Some(_) => Ok(()),
    }
}

/// True for addresses on the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64/10
                || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0/24
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
                || (s[0] & 0xffc0) == 0xfe80 // link local fe80::/10
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || (s[0] == 0x0064 && s[1] == 0xff9b)) // NAT64 can reach v4 private space
        }
    }
}

/// System DNS, with every answer filtered to public addresses. An
/// answer with no public address fails the connection.
struct PublicOnlyResolver;

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .filter(|a| is_public(a.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(format!("{host} {BLOCKED_MSG}").into());
            }
            let it: Addrs = Box::new(addrs.into_iter());
            Ok(it)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(u: &str) -> bool {
        url_allowed(&url::Url::parse(u).unwrap()).is_ok()
    }

    #[test]
    fn refuses_private_and_odd_urls() {
        assert!(allowed("https://gallery46shop.bigcartel.com/products.json"));
        assert!(allowed("http://example.com/"));
        assert!(!allowed("ftp://example.com/"));
        assert!(!allowed("file:///etc/passwd"));
        assert!(!allowed("http://localhost/"));
        assert!(!allowed("http://127.0.0.1/"));
        assert!(!allowed("http://169.254.169.254/latest/meta-data"));
        assert!(!allowed("http://10.0.0.5/"));
        assert!(!allowed("http://[::1]/"));
        assert!(!allowed("http://[::ffff:127.0.0.1]/"));
        assert!(!allowed("http://example.com:5432/"));
        assert!(!allowed("http://user:pw@example.com/"));
        assert!(!allowed("http://intranet/"));
    }

    #[test]
    fn public_ranges() {
        assert!(is_public("8.8.8.8".parse().unwrap()));
        assert!(!is_public("100.64.0.1".parse().unwrap()));
        assert!(!is_public("192.168.1.1".parse().unwrap()));
        assert!(!is_public("fd00::1".parse().unwrap()));
        assert!(is_public("2606:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn fixed_fetcher_serves_map_and_caps_size() {
        let mut m = HashMap::new();
        m.insert(
            "https://shop.example.com/products.json".to_string(),
            ("application/json".to_string(), b"[]".to_vec()),
        );
        let f = Fetcher::fixed(m);
        let got = f
            .get("https://shop.example.com/products.json", 10)
            .await
            .unwrap();
        assert_eq!(got.bytes, b"[]");
        assert!(matches!(
            f.get("https://shop.example.com/products.json", 1).await,
            Err(FetchError::TooLarge)
        ));
        assert!(matches!(
            f.get("https://shop.example.com/nope", 10).await,
            Err(FetchError::Status(404))
        ));
        assert!(matches!(
            f.get("http://127.0.0.1/x", 10).await,
            Err(FetchError::Blocked)
        ));
    }
}
