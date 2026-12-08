use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use komaros_core::error::{KomarError, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchedPage {
    pub url: String,
    pub final_url: String,
    pub title: String,
    pub mime: String,
    pub text: String,
    pub truncated: bool,
}

/// Reject non-HTTP schemes and malformed URLs before any request is made.
pub fn check_url_syntax(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|e| KomarError::BadRequest(format!("invalid URL: {e}")))?;
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(KomarError::BadRequest(format!(
                "scheme {other} is not allowed; only http and https"
            )))
        }
    }
    if url.host_str().unwrap_or("").is_empty() {
        return Err(KomarError::BadRequest("URL has no host".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(KomarError::BadRequest(
            "URLs with embedded credentials are refused".into(),
        ));
    }
    Ok(url)
}

/// True for addresses that must never be reached by the search module unless
/// the operator explicitly allows private networks.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_v4(mapped);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn is_forbidden_v4(v4: Ipv4Addr) -> bool {
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || v4.octets()[0] == 0
        || (v4.octets()[0] == 169 && v4.octets()[1] == 254)
        // CGNAT 100.64.0.0/10 (includes some Tailscale ranges)
        || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
        // 198.18.0.0/15 benchmarking
        || (v4.octets()[0] == 198 && (18..20).contains(&v4.octets()[1]))
}

/// Resolve the host and refuse private targets. DNS rebinding is mitigated by
/// pinning the resolved address in the HTTP client for each request.
pub async fn resolve_and_guard(url: &Url, allow_private: bool) -> Result<Vec<IpAddr>> {
    if allow_private {
        return Ok(vec![]);
    }
    let host = url
        .host_str()
        .ok_or_else(|| KomarError::BadRequest("URL has no host".into()))?;
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<IpAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| KomarError::BadRequest(format!("cannot resolve {host}: {e}")))?
        .map(|s| s.ip())
        .collect();
    if addrs.is_empty() {
        return Err(KomarError::BadRequest(format!(
            "{host} resolved to nothing"
        )));
    }
    for ip in &addrs {
        if is_forbidden_ip(*ip) {
            return Err(KomarError::PermissionDenied(format!(
                "{host} resolves to the private address {ip}; SSRF protection refused the request"
            )));
        }
    }
    Ok(addrs)
}

fn client() -> Result<reqwest::Client> {
    client_pinned(None)
}

fn client_pinned(pin: Option<(&str, SocketAddr)>) -> Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .user_agent("KomarOS/0.1 (+local assistant)")
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8));
    if let Some((host, addr)) = pin {
        builder = builder.resolve(host, addr);
    }
    builder
        .build()
        .map_err(|e| KomarError::Backend(e.to_string()))
}

/// DuckDuckGo HTML endpoint: no API key, no tracking, works offline-of-cloud.
pub async fn search_duckduckgo(
    query: &str,
    limit: usize,
    allow_private: bool,
) -> Result<Vec<SearchResult>> {
    let url = Url::parse_with_params("https://html.duckduckgo.com/html/", &[("q", query)])
        .map_err(|e| KomarError::BadRequest(e.to_string()))?;
    resolve_and_guard(&url, allow_private).await?;
    let resp = client()?
        .get(url.clone())
        .send()
        .await
        .map_err(|e| KomarError::Backend(format!("DuckDuckGo: {e}")))?;
    if !resp.status().is_success() {
        return Err(KomarError::Backend(format!(
            "DuckDuckGo returned {}",
            resp.status()
        )));
    }
    let html = resp
        .text()
        .await
        .map_err(|e| KomarError::Backend(format!("DuckDuckGo body: {e}")))?;
    Ok(parse_duckduckgo(&html, limit))
}

/// Parse the DuckDuckGo HTML result page. Split out for tests.
pub fn parse_duckduckgo(html: &str, limit: usize) -> Vec<SearchResult> {
    let link_re =
        Regex::new(r#"(?is)<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#)
            .unwrap();
    let snippet_re =
        Regex::new(r#"(?is)<a[^>]*class="[^"]*result__snippet[^"]*"[^>]*>(.*?)</a>"#).unwrap();
    let snippets: Vec<String> = snippet_re
        .captures_iter(html)
        .map(|c| crate::documents::html_to_text(&c[1]))
        .collect();
    let mut out = vec![];
    for (i, cap) in link_re.captures_iter(html).enumerate() {
        if out.len() >= limit {
            break;
        }
        let title = crate::documents::html_to_text(&cap[2]);
        if title.trim().is_empty() {
            continue;
        }
        let href = html_unescape(&cap[1]);
        let url = decode_ddg_redirect(&href).unwrap_or(href);
        out.push(SearchResult {
            title,
            url,
            snippet: snippets.get(i).cloned().unwrap_or_default(),
            source: "duckduckgo".into(),
        });
    }
    out
}

fn decode_ddg_redirect(href: &str) -> Option<String> {
    let absolute = if href.starts_with("//") {
        format!("https:{href}")
    } else {
        href.to_string()
    };
    let url = Url::parse(&absolute).ok()?;
    if !url.host_str()?.contains("duckduckgo.com") {
        return None;
    }
    url.query_pairs()
        .find(|(k, _)| k == "uddg")
        .map(|(_, v)| v.to_string())
}

pub async fn search_wikipedia(
    query: &str,
    limit: usize,
    allow_private: bool,
) -> Result<Vec<SearchResult>> {
    let url = Url::parse_with_params(
        "https://en.wikipedia.org/w/api.php",
        &[
            ("action", "query"),
            ("list", "search"),
            ("srsearch", query),
            ("format", "json"),
            ("utf8", "1"),
            ("srlimit", &limit.min(20).to_string()),
        ],
    )
    .map_err(|e| KomarError::BadRequest(e.to_string()))?;
    resolve_and_guard(&url, allow_private).await?;
    let resp = client()?
        .get(url)
        .send()
        .await
        .map_err(|e| KomarError::Backend(format!("Wikipedia: {e}")))?;
    if !resp.status().is_success() {
        return Err(KomarError::Backend(format!(
            "Wikipedia returned {}",
            resp.status()
        )));
    }
    let value: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| KomarError::Backend(format!("Wikipedia JSON: {e}")))?;
    Ok(parse_wikipedia(&value, limit))
}

pub fn parse_wikipedia(value: &serde_json::Value, limit: usize) -> Vec<SearchResult> {
    value
        .pointer("/query/search")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .take(limit)
                .filter_map(|item| {
                    let title = item.get("title")?.as_str()?.to_string();
                    let snippet = crate::documents::html_to_text(
                        item.get("snippet").and_then(|s| s.as_str()).unwrap_or(""),
                    );
                    Some(SearchResult {
                        url: format!("https://en.wikipedia.org/wiki/{}", title.replace(' ', "_")),
                        title,
                        snippet,
                        source: "wikipedia".into(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Search with the configured provider, falling back to Wikipedia when the web
/// engine returns nothing.
pub async fn search(
    query: &str,
    provider: &str,
    limit: usize,
    allow_private: bool,
) -> Result<Vec<SearchResult>> {
    let limit = limit.clamp(1, 20);
    match provider {
        "wikipedia" => search_wikipedia(query, limit, allow_private).await,
        _ => {
            let primary = search_duckduckgo(query, limit, allow_private).await?;
            if !primary.is_empty() {
                return Ok(primary);
            }
            match search_wikipedia(query, limit, allow_private).await {
                Ok(fallback) if !fallback.is_empty() => Ok(fallback),
                _ => Ok(primary),
            }
        }
    }
}

/// Fetch a page and reduce it to text. Redirects are followed manually so each
/// hop passes the SSRF guard.
pub async fn fetch(raw_url: &str, allow_private: bool, max_bytes: usize) -> Result<FetchedPage> {
    let mut url = check_url_syntax(raw_url)?;
    let max_bytes = max_bytes.clamp(16 * 1024, 8 * 1024 * 1024);
    for hop in 0..4 {
        let addrs = resolve_and_guard(&url, allow_private).await?;
        let host = url.host_str().unwrap_or_default().to_string();
        let port = url.port_or_known_default().unwrap_or(443);
        let pin = addrs
            .first()
            .map(|ip| (host.as_str(), SocketAddr::new(*ip, port)));
        let client = client_pinned(pin)?;
        let resp = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| KomarError::Backend(format!("fetch {url}: {e}")))?;
        if resp.status().is_redirection() {
            if hop == 3 {
                return Err(KomarError::BadRequest("too many redirects".into()));
            }
            let location = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| KomarError::BadRequest("redirect without Location".into()))?;
            url = url
                .join(location)
                .map_err(|e| KomarError::BadRequest(format!("bad redirect: {e}")))?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(KomarError::Backend(format!(
                "fetch {url} returned {}",
                resp.status()
            )));
        }
        let mime = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        let mut body = Vec::new();
        let mut stream = resp.bytes_stream();
        use futures_util::StreamExt;
        let mut truncated = false;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| KomarError::Backend(format!("body: {e}")))?;
            body.extend_from_slice(&chunk);
            if body.len() >= max_bytes {
                body.truncate(max_bytes);
                truncated = true;
                break;
            }
        }
        let raw = String::from_utf8_lossy(&body).to_string();
        let (text, title) = if mime == "text/html" || mime == "application/xhtml+xml" {
            (crate::documents::html_to_text(&raw), extract_title(&raw))
        } else if mime.starts_with("text/") || mime.contains("json") || mime.contains("xml") {
            (raw, String::new())
        } else {
            return Err(KomarError::Unsupported(format!(
                "cannot extract text from {mime}"
            )));
        };
        return Ok(FetchedPage {
            url: raw_url.to_string(),
            final_url: url.to_string(),
            title,
            mime,
            text,
            truncated,
        });
    }
    Err(KomarError::BadRequest("too many redirects".into()))
}

fn extract_title(html: &str) -> String {
    Regex::new(r"(?is)<title[^>]*>(.*?)</title>")
        .ok()
        .and_then(|re| {
            re.captures(html)
                .map(|c| crate::documents::html_to_text(&c[1]))
        })
        .unwrap_or_default()
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x2F;", "/")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_guard_blocks_private_targets() {
        assert!(check_url_syntax("file:///etc/passwd").is_err());
        assert!(check_url_syntax("http://user:pass@example.com/").is_err());
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
        ] {
            let ip: IpAddr = ip.parse().unwrap();
            assert!(is_forbidden_ip(ip), "{ip} should be forbidden");
        }
        assert!(!is_forbidden_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_forbidden_ip("2606:4700::1111".parse().unwrap()));
    }

    #[test]
    fn ssrf_guard_resolves_public_hosts() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let url = check_url_syntax("https://example.com/").unwrap();
        let result = rt.block_on(resolve_and_guard(&url, false));
        // Offline sandboxes may fail DNS; that is still a safe failure.
        if let Ok(addrs) = result {
            assert!(addrs.iter().all(|ip| !is_forbidden_ip(*ip)));
        }
    }

    #[test]
    fn parses_duckduckgo_results() {
        let html = r##"
        <div class="result">
          <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fdocs&amp;rut=abc">Example <b>Docs</b></a>
          <a class="result__snippet" href="#">The documentation &amp; guide.</a>
        </div>
        <div class="result">
          <a class="result__a" href="https://rust-lang.org/">Rust</a>
          <a class="result__snippet" href="#">A language.</a>
        </div>"##;
        let results = parse_duckduckgo(html, 10);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].url, "https://example.com/docs");
        assert_eq!(results[0].title, "Example Docs");
        assert!(results[0].snippet.contains("documentation & guide"));
        assert_eq!(results[1].url, "https://rust-lang.org/");
    }

    #[test]
    fn parses_wikipedia_payload() {
        let value = serde_json::json!({
            "query": {"search": [
                {"title": "Rust (programming language)", "snippet": "A <span>systems</span> language"}
            ]}
        });
        let results = parse_wikipedia(&value, 5);
        assert_eq!(results.len(), 1);
        assert!(results[0].url.contains("Rust_"));
        assert_eq!(results[0].snippet, "A systems language");
    }

    #[test]
    fn respects_result_limit() {
        let html = (0..10)
            .map(|i| format!(r#"<a class="result__a" href="https://e{i}.com/">T{i}</a>"#))
            .collect::<String>();
        assert_eq!(parse_duckduckgo(&html, 3).len(), 3);
    }

    #[test]
    fn title_extraction() {
        assert_eq!(
            extract_title("<html><title>Hello &amp; bye</title>"),
            "Hello & bye"
        );
    }
}
