use model::constants::RC_SRC_URL_PARAM_NAME;
use url::Url;

pub static FETCH_WRAPPER_JS: &[u8] = include_bytes!("fetchWrapper.js");

pub fn add_preview_scripts(html: &mut String) {
    let head_start_index = match html.match_indices("<head>").map(|p| p.0).next() {
        Some(head_start_index) => Some(head_start_index + 6),
        None => {
            let head_start_index = html.match_indices("<head ").map(|p| p.0).next();
            if let Some(head_start_index) = head_start_index {
                find_from_byte_index(html, head_start_index, ">").map(|end_index| end_index + 1)
            } else {
                None
            }
        }
    };

    let head_end_index = html.match_indices("</head>").map(|p| p.0).next();

    if let Some(head_start_index) = head_start_index
        && head_end_index.is_some()
    {
        let script_text = String::from_utf8_lossy(FETCH_WRAPPER_JS).to_string();

        html.insert_str(
            head_start_index,
            &format!("<script lang=\"javascript\">{}</script>", script_text),
        );
    }
}

pub fn build_base_url(url: &str) -> String {
    if let Ok(mut base_url) = Url::parse(url) {
        base_url.set_query(None);
        base_url.to_string()
    } else {
        url.to_owned()
    }
}

pub fn replace_absolute_links(html: &mut String, base_url: &str, referer: &str) {
    replace_absolute_links_by_attr_part(html, "href=\"", "\"", base_url, referer);
    replace_absolute_links_by_attr_part(html, "href='", "'", base_url, referer);

    replace_absolute_links_by_attr_part(html, "src=\"", "\"", base_url, referer);
    replace_absolute_links_by_attr_part(html, "src='", "'", base_url, referer);

    replace_absolute_links_by_attr_part(html, "background:url(", ")", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background:url('", "'", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background:url(\"", "\"", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background: url(", ")", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background: url('", "'", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background: url(\"", "\"", base_url, referer);

    replace_absolute_links_by_attr_part(html, "background-image:url(", ")", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background-image:url('", "'", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background-image:url(\"", "\"", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background-image: url(", ")", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background-image: url('", "'", base_url, referer);
    replace_absolute_links_by_attr_part(html, "background-image: url(\"", "\"", base_url, referer);
}

fn replace_absolute_links_by_attr_part(
    html: &mut String,
    start_attr_part: &str,
    end_attr_part: &str,
    base_url: &str,
    referer: &str,
) {
    let indexes = html.match_indices(&start_attr_part).map(|p| p.0).collect::<Vec<usize>>();
    let mut offset: i32 = 0;
    for i in indexes {
        let start_index = (i as i32 + start_attr_part.len() as i32 + offset) as usize;
        if let Some(end_index) = find_from_byte_index(html, start_index, end_attr_part)
            && let Some(href) = html.get(start_index..end_index)
            && let Some(url) = convert_url(href, base_url, referer)
        {
            html.replace_range(start_index..end_index, &url);
            offset += url.len() as i32 - (end_index - start_index) as i32
        }
    }
}

fn convert_url(url: &str, base_url: &str, referer: &str) -> Option<String> {
    if is_absolute_url(url) {
        if let Some(converted_url) = convert_absolute_url(url, referer) {
            return Some(converted_url);
        }
    } else if is_special_url(url) {
        return None;
    }

    if let Ok(base_url) = Url::parse(base_url)
        && let Ok(url) = base_url.join(url)
    {
        return Some(format!(
            "{}{}",
            url.path(),
            match url.query() {
                Some(query) => format!("?{}", query),
                None => "".to_owned(),
            }
        ));
    }
    None
}

fn find_from_byte_index(haystack: &str, start_at: usize, needle: &str) -> Option<usize> {
    haystack
        .get(start_at..)
        .and_then(|sub_slice| sub_slice.find(needle))
        .map(|relative_index| start_at + relative_index)
}

fn is_absolute_url(url_str: &str) -> bool {
    let url_str = url_str.trim();
    url_str.starts_with("http://") || url_str.starts_with("https://") || url_str.starts_with("//")
}

fn convert_absolute_url(src_url: &str, base_url: &str) -> Option<String> {
    let src_url = src_url.trim();

    if src_url.is_empty() {
        return None;
    }

    // None absolute
    if !is_absolute_url(src_url) {
        return Some(src_url.to_owned());
    }

    // Special URLs
    if is_special_url(src_url) {
        return Some(src_url.to_owned());
    }

    if let Ok(base_url) = Url::parse(base_url) {
        let mut src_url = src_url.to_string();
        if src_url.starts_with("//") {
            src_url.insert_str(0, &format!("{}:", base_url.scheme()));
        }

        if let Ok(mut url) = Url::parse(&src_url) {
            // Rewriting can fail when the referer carries no usable host (a scheme
            // that cannot be a base, like `mailto:`, makes `host_str()` None, and
            // `set_host` rejects an empty host for http(s)); the link is then left
            // unconverted instead of panicking the whole preview.
            let host = base_url.host_str();
            if url.set_scheme(base_url.scheme()).is_ok()
                && host.is_some()
                && url.set_host(host).is_ok()
                && url.set_port(base_url.port()).is_ok()
            {
                url.query_pairs_mut().append_pair(RC_SRC_URL_PARAM_NAME, &src_url);
                return Some(url.to_string());
            }
        }
    }

    Some(src_url.to_owned())
}

fn is_special_url(url: &str) -> bool {
    url.starts_with("'")
        || url.starts_with("\"")
        || url.starts_with("data:")
        || url.starts_with("javascript:")
        || url.starts_with("mailto:")
        || url.starts_with("tel:")
        || url.starts_with('#')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_url_is_rewritten_to_the_proxy() {
        let converted =
            convert_absolute_url("http://example.com/a.css", "http://127.0.0.1:3005/rest_client")
                .unwrap();
        assert!(converted.starts_with("http://127.0.0.1:3005/"));
        assert!(converted.contains(&format!(
            "{RC_SRC_URL_PARAM_NAME}=http%3A%2F%2Fexample.com%2Fa.css"
        )));
    }

    #[test]
    fn protocol_relative_url_gets_the_referer_scheme() {
        let converted =
            convert_absolute_url("//example.com/a.css", "https://127.0.0.1:3005/x").unwrap();
        assert!(converted.starts_with("https://127.0.0.1:3005/"));
    }

    #[test]
    fn referer_without_a_host_leaves_the_link_unconverted() {
        // The old code panicked here: `host_str()` is None for a scheme that cannot
        // be a base, and `set_host(Some(""))` rejects an empty host for http(s).
        let convert =
            convert_absolute_url("http://example.com/a.css", "mailto:someone@example.com");
        assert_eq!(convert.as_deref(), Some("http://example.com/a.css"));
    }
}
