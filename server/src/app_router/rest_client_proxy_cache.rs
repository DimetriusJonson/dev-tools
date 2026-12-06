use std::sync::RwLock;
use std::time::{Duration, Instant};
use std::{collections::HashMap, sync::LazyLock};

use model::constants::RC_BASE_URL_COOKIE_NAME;

/// The cache only splices redirect/preview chains together, so entries are expendable:
/// an expiry and a hard cap keep the process-wide map from growing without bound for
/// the whole app lifetime.
const ENTRY_TTL: Duration = Duration::from_secs(15 * 60);
const MAX_ENTRIES: usize = 1024;

static PROXY_CACHE: LazyLock<RwLock<HashMap<String, (Instant, String)>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

fn build_proxy_cache_key(base_url: &str, path: &str, query: Option<String>) -> String {
    let mut query_str = query
        .map(|q| {
            q.split('&')
                .filter(|qv| !qv.starts_with(&format!("{}=", RC_BASE_URL_COOKIE_NAME)))
                .collect::<Vec<&str>>()
                .join("&")
        })
        .unwrap_or_default();
    if !query_str.is_empty() {
        query_str.insert(0, '?');
    }

    format!("{}:{}{}", base_url, path, query_str)
}

fn evict(cache: &mut HashMap<String, (Instant, String)>) {
    cache.retain(|_, (inserted_at, _)| inserted_at.elapsed() < ENTRY_TTL);
    // The map is an optimization only; when it is still full after the TTL sweep,
    // dropping everything is cheaper and safer than tracking insertion order.
    if cache.len() >= MAX_ENTRIES {
        cache.clear();
    }
}

pub fn get_proxy_cached_value(base_url: &str, path: &str, query: Option<String>) -> Option<String> {
    let key = build_proxy_cache_key(base_url, path, query);

    //info!("get cache {}", key);
    if let Ok(cache) = PROXY_CACHE.read() {
        return cache.get(&key).map(|(_, value)| value.clone());
    }
    None
}

pub fn set_proxy_cached_value(base_url: &str, path: &str, query: Option<String>, value: String) {
    let key = build_proxy_cache_key(base_url, path, query);

    //info!("*** set cache {}", key);

    if let Ok(mut cache) = PROXY_CACHE.write() {
        evict(&mut cache);
        cache.insert(key, (Instant::now(), value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_then_get_roundtrip() {
        set_proxy_cached_value(
            "http://base-a",
            "/preview",
            None,
            "http://target-a/page".to_owned(),
        );
        assert_eq!(
            get_proxy_cached_value("http://base-a", "/preview", None).as_deref(),
            Some("http://target-a/page")
        );
    }

    #[test]
    fn base_url_cookie_param_is_ignored_in_key() {
        set_proxy_cached_value(
            "http://base-b",
            "/p",
            Some(format!("x=1&{RC_BASE_URL_COOKIE_NAME}=http://base-b")),
            "http://target-b".to_owned(),
        );
        assert_eq!(
            get_proxy_cached_value("http://base-b", "/p", Some("x=1".to_owned())).as_deref(),
            Some("http://target-b")
        );
    }

    #[test]
    fn different_base_urls_do_not_collide() {
        set_proxy_cached_value("http://base-c", "/p", None, "http://target-c1".to_owned());
        set_proxy_cached_value("http://base-d", "/p", None, "http://target-c2".to_owned());
        assert_eq!(
            get_proxy_cached_value("http://base-c", "/p", None).as_deref(),
            Some("http://target-c1")
        );
        assert_eq!(
            get_proxy_cached_value("http://base-d", "/p", None).as_deref(),
            Some("http://target-c2")
        );
    }
}