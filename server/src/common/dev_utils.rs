use std::{collections::HashMap, net::SocketAddr};

use http::{HeaderMap, HeaderValue, Uri};

pub fn extract_uri_query_params(uri: &Uri) -> HashMap<&str, &str> {
    if let Some(query_str) = uri.query() {
        query_str
            .split('&')
            .filter(|pair| !pair.is_empty())
            .filter_map(|pair| {
                let mut parts = pair.splitn(2, '=');
                let key = parts.next()?;
                let value = parts.next().unwrap_or("");
                Some((key, value))
            })
            .collect()
    } else {
        HashMap::new()
    }
}

pub fn is_mime_image(mime_type: &str) -> bool {
    matches!(
        mime_type,
        "image/bmp" | "image/png" | "image/jpeg" | "image/webp" | "image/gif" | "image/apng"
    )
}

/// Client IP for allowlist checks. `x-forwarded-for` is only honoured when the TCP peer
/// is loopback (a reverse proxy on the same host); from anywhere else the header is
/// client-controlled and would let anyone spoof an allowlisted IP.
pub fn resolve_request_ip(headers: &HeaderMap, client_addr: SocketAddr) -> String {
    let real_ip = client_addr.ip().to_string();

    if client_addr.ip().is_loopback() {
        if let Some(value) =
            headers.get("x-forwarded-for").and_then(|val| val.to_str().ok())
        {
            let first = value.split(',').next().unwrap_or_default().trim();
            if !first.is_empty() {
                return first.to_owned();
            }
        }
    }

    real_ip
}

/// Builds a `Content-Disposition` value from an arbitrary, user-supplied file name. The
/// legacy `filename` parameter gets a sanitised name (quotes, control characters and
/// path separators removed) and an RFC 5987 `filename*` carries the percent-encoded
/// original, so neither header parsing nor the download name can be broken or forged.
pub fn build_content_disposition(
    file_name: &str,
) -> Result<HeaderValue, http::header::InvalidHeaderValue> {
    // The legacy `filename` parameter must stay printable ASCII (header values reject
    // the rest); browsers pick the percent-encoded `filename*` when both are present.
    let sanitized: String = file_name
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control() && *c != '"' && *c != '\\' && *c != '/')
        .collect();
    let sanitized = if sanitized.trim().is_empty() { "file".to_owned() } else { sanitized };
    let encoded = urlencoding::encode(file_name);

    format!("attachment; filename=\"{sanitized}\"; filename*=UTF-8''{encoded}").parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(ip: [u8; 4]) -> SocketAddr {
        SocketAddr::from((std::net::IpAddr::V4(std::net::Ipv4Addr::from(ip)), 5000))
    }

    #[test]
    fn no_forwarded_header_uses_peer_ip() {
        let headers = HeaderMap::new();
        assert_eq!(resolve_request_ip(&headers, peer([127, 0, 0, 1])), "127.0.0.1");
        assert_eq!(resolve_request_ip(&headers, peer([203, 0, 113, 7])), "203.0.113.7");
    }

    #[test]
    fn forwarded_for_trusted_only_from_loopback() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "1.2.3.4".parse().unwrap());

        // External peer: the header is spoofable and must be ignored.
        assert_eq!(resolve_request_ip(&headers, peer([203, 0, 113, 7])), "203.0.113.7");

        // Loopback peer (local reverse proxy): trusted.
        assert_eq!(resolve_request_ip(&headers, peer([127, 0, 0, 1])), "1.2.3.4");
    }

    #[test]
    fn forwarded_for_takes_first_hop() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", " 1.2.3.4 , 5.6.7.8".parse().unwrap());
        assert_eq!(resolve_request_ip(&headers, peer([127, 0, 0, 1])), "1.2.3.4");
    }

    #[test]
    fn empty_forwarded_for_falls_back_to_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "".parse().unwrap());
        assert_eq!(resolve_request_ip(&headers, peer([127, 0, 0, 1])), "127.0.0.1");
    }

    #[test]
    fn parses_query_pairs() {
        let uri = "/x?a=1&b=&c&&".parse::<Uri>().unwrap();
        let params = extract_uri_query_params(&uri);
        assert_eq!(params.get("a"), Some(&"1"));
        assert_eq!(params.get("b"), Some(&""));
        assert_eq!(params.get("c"), Some(&""));
        assert_eq!(params.get("missing"), None);

        let uri = "/x".parse::<Uri>().unwrap();
        assert!(extract_uri_query_params(&uri).is_empty());
    }

    #[test]
    fn detects_image_mime_types() {
        assert!(is_mime_image("image/png"));
        assert!(is_mime_image("image/jpeg"));
        assert!(!is_mime_image("image/svg+xml"));
        assert!(!is_mime_image("application/octet-stream"));
        assert!(!is_mime_image(""));
    }

    #[test]
    fn content_disposition_strips_control_chars_and_quotes() {
        let value = build_content_disposition("ev\"il\r\nname.exe").unwrap();
        let value = value.to_str().unwrap();

        assert!(value.contains("filename=\"evilname.exe\""), "{value}");
        assert!(value.contains("filename*=UTF-8''ev%22il%0D%0Aname.exe"), "{value}");
        assert!(!value.contains('\n') && !value.contains('\r'));
    }

    #[test]
    fn content_disposition_encodes_non_ascii() {
        let value = build_content_disposition("файл.txt").unwrap();
        let value = value.to_str().unwrap();
        assert!(value.contains("filename*=UTF-8''%D1%84%D0%B0%D0%B9%D0%BB.txt"), "{value}");
        // The legacy parameter drops the non-ASCII part instead of breaking the header.
        assert!(value.contains("filename=\".txt\""), "{value}");
    }

    #[test]
    fn content_disposition_falls_back_for_unusable_names() {
        let value = build_content_disposition("\r\n\t").unwrap();
        let value = value.to_str().unwrap();
        assert!(value.contains("filename=\"file\""), "{value}");

        let value = build_content_disposition("").unwrap();
        let value = value.to_str().unwrap();
        assert!(value.contains("filename=\"file\""), "{value}");
    }
}
