use std::{net::SocketAddr, str::FromStr};

use crate::{
    app_router::rest_client_proxy_cache::{get_proxy_cached_value, set_proxy_cached_value},
    common::{
        app_error::AppError,
        app_state::AppState,
        dev_utils::{extract_uri_query_params, resolve_request_ip},
        html_previewer::{add_preview_scripts, replace_absolute_links},
    },
};
use axum::{
    Json,
    body::{self, Body},
    extract::{ConnectInfo, Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};
use axum_extra::extract::{CookieJar, cookie::Cookie};
use http::{HeaderMap, HeaderName, HeaderValue, Method, header};
use model::{
    constants::{RC_BASE_URL_COOKIE_NAME, RC_REQ_DATA_PARAM_NAME, RC_SRC_URL_PARAM_NAME},
    restclient::rest_client_request::RestClientRequest,
};
use reqwest::{Client, Url};
use serde_json::json;

pub async fn rest_client_proxy_middleware(
    State(app_state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    routes_paths: Vec<&str>,
    req: Request,
    next: Next,
) -> Result<Response<Body>, AppError> {
    let referer_raw =
        req.headers().get(header::REFERER).map(|hv| hv.to_str().ok()).unwrap_or_default();

    let req_uri = req.uri().to_owned();

    let referer = referer_raw
        .map(|referer_raw| {
            urlencoding::decode(referer_raw).ok().map(|referer| Url::parse(&referer).ok())
        })
        .unwrap_or_default()
        .unwrap_or_default();

    if (!routes_paths.contains(&req.uri().path())
        || (referer.to_owned().is_some_and(|referer| !routes_paths.contains(&referer.path()))))
        && is_proxy_allow(&req, &app_state, addr)
    {
        let cookie_jar = CookieJar::from_headers(req.headers());
        if let Some(cookie) = cookie_jar.get(RC_BASE_URL_COOKIE_NAME) {
            let request = build_request(req, cookie, &referer).await?;

            let response = request.send().await?;
            //debug!("-> PROXY RESPONSE {} {}", response.status(), response.url().to_string());

            if let Some(content_length) = response.content_length()
                && content_length > app_state.max_content_length
            {
                return Err(AppError::BadRequest(format!(
                    "Proxy middleware: The response size is too large (max={}, actual={}).",
                    app_state.max_content_length, content_length
                )));
            }

            let response_status = response.status();

            let mut headers = response.headers().clone();
            replace_cookies_domain(&mut headers);

            let body =
                build_response_body(response, &req_uri.to_string(), referer, &mut headers).await?;

            return Ok((response_status, headers, body).into_response());
        }
    }

    let mut response = next.run(req).await;
    // `append`, not `insert`: the response may carry its own Set-Cookie headers from
    // the inner handler, and clearing the preview cookie must not wipe those out.
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&format!("{}=''; max-age=0; path=/", RC_BASE_URL_COOKIE_NAME))
            .expect("Cant create header value"),
    );
    Ok(response)
}

async fn build_request(
    req: Request,
    cookie: &Cookie<'_>,
    referer: &Option<Url>,
) -> Result<reqwest::RequestBuilder, AppError> {
    let rc_base_url = cookie.value().trim_end_matches("/");

    let url_param = extract_uri_query_params(req.uri())
        .get(RC_SRC_URL_PARAM_NAME)
        .map(|url| urlencoding::decode(url).ok().map(|url| url.to_string()))
        .unwrap_or(None);

    let request_data = match extract_uri_query_params(req.uri()).get(RC_REQ_DATA_PARAM_NAME) {
        Some(value) => {
            Some(serde_json::from_str::<RestClientRequest>(urlencoding::decode(value)?.as_ref())?)
        }
        None => None,
    };

    //debug!("url_param={:?} cached_request={:?}", url_param, cached_request);

    let mut path = req.uri().path();
    if path.starts_with('/') {
        path = &path[1..];
    }

    let base_url = if let Some(referer) = &referer
        && let Some(parent_base_url) =
            get_proxy_cached_value(rc_base_url, referer.path(), normalize_query(referer.query()))
        && let Ok(parent_base_url) = Url::parse(&parent_base_url)
    {
        parent_base_url
    } else {
        Url::parse(rc_base_url)?
    };

    let base_origin = base_origin(&base_url);

    let url = match &url_param {
        Some(url_param) => url_param.to_owned(),
        None => format!(
            "{base_origin}/{path}{}",
            req.uri().query().map(|query| format!("?{query}")).unwrap_or_default()
        ),
    };

    if let Some(url_param) = url_param {
        set_proxy_cached_value(
            rc_base_url,
            req.uri().path(),
            normalize_query(req.uri().query()),
            url_param.to_owned(),
        );
    }

    let mut reqwest_headers = match &request_data {
        Some(request_data) => {
            let mut headers = HeaderMap::new();
            for h in request_data.headers() {
                headers.append(HeaderName::from_str(&h.0)?, HeaderValue::from_str(&h.1)?);
            }
            headers
        }
        None => req.headers().clone(),
    };

    clean_request_headers(&mut reqwest_headers)?;

    if let Some(referer) = &referer {
        let referer = if referer.path() == "/rest_client" { &base_url } else { referer };
        reqwest_headers.append(
            header::REFERER,
            format!(
                "{base_origin}{}{}",
                referer.path(),
                normalize_query(referer.query())
                    .map(|q| if !q.is_empty() { format!("?{q}") } else { q })
                    .unwrap_or_default()
            )
            .parse()?,
        );
    }

    if reqwest_headers.get(header::ORIGIN).is_some() {
        reqwest_headers.remove(header::ORIGIN);
        if let Ok(header_value) = base_url.origin().ascii_serialization().parse() {
            reqwest_headers.append(header::ORIGIN, header_value);
        }
    }

    remove_base_cookie(&mut reqwest_headers);

    let reqwest_method = match &request_data {
        Some(request_data) => Method::from_str(request_data.method())?,
        None => req.method().to_owned(),
    };

    //debug!("PROXY SEND {} {} \n {:?}", reqwest_method, url, reqwest_headers);
    Ok(Client::builder()
        .danger_accept_invalid_certs(true)
        .build()?
        .request(reqwest_method, &url)
        .headers(reqwest_headers)
        .body({
            match &request_data {
                Some(request_data) => reqwest::Body::from(
                    request_data
                        .body_bytes()
                        .map_err(|err| AppError::BadRequest(err.to_string()))?,
                ),
                None => {
                    let body_stream = req.into_body();
                    reqwest::Body::from(body::to_bytes(body_stream, usize::MAX).await?)
                }
            }
        }))
}

/// `scheme://host[:port]`; the explicit port is kept unless it is the scheme default,
/// which the previous `scheme://host_str()` assembly dropped entirely.
fn base_origin(base_url: &Url) -> String {
    let default_port = match base_url.scheme() {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    };
    let port_suffix = match base_url.port() {
        Some(port) if Some(port) != default_port => format!(":{port}"),
        _ => String::new(),
    };

    format!(
        "{}://{}{}",
        base_url.scheme(),
        base_url.host_str().unwrap_or_default(),
        port_suffix
    )
}

fn clean_request_headers(headers: &mut HeaderMap) -> Result<(), AppError> {
    headers.remove(header::FORWARDED);
    headers.remove(HeaderName::from_str("x-forwarded-for")?);
    headers.remove(HeaderName::from_str("x-forwarded-host")?);
    headers.remove(HeaderName::from_str("x-forwarded-proto")?);
    headers.remove(HeaderName::from_str("x-real-ip")?);
    headers.remove(header::HOST);
    headers.remove(header::REFERER);
    headers.remove(header::ACCEPT_ENCODING);

    let vercel_headers = headers
        .iter()
        .map(|(name, _value)| name.to_string())
        .filter(|name| name.starts_with("x-vercel-"))
        .collect::<Vec<String>>();

    for name in vercel_headers {
        headers.remove(HeaderName::from_str(&name)?);
    }

    Ok(())
}

async fn build_response_body(
    response: reqwest::Response,
    request_url: &str,
    referer: Option<Url>,
    headers: &mut HeaderMap,
) -> Result<Body, AppError> {
    if let Some(content_type) = response.headers().get(http::header::CONTENT_TYPE)
        && let Ok(content_type) = content_type.to_str()
        && content_type.contains("text/html")
        && let Some(referer) = referer
    {
        let mut html = response.text().await?;

        add_preview_scripts(&mut html);

        let local_url = format!("{}{}", referer.origin().ascii_serialization(), request_url);

        replace_absolute_links(&mut html, &local_url, referer.as_str());

        let body = Body::from(html);
        headers.remove(header::CONTENT_LENGTH);
        headers.remove(header::CONTENT_ENCODING);
        headers.remove(header::TRANSFER_ENCODING);
        headers.remove(header::CONTENT_SECURITY_POLICY_REPORT_ONLY);
        headers.remove(header::CONTENT_SECURITY_POLICY);
        headers.remove(header::HeaderName::from_static("cross-origin-opener-policy"));
        Ok(body)
    } else {
        Ok(Body::from_stream(response.bytes_stream()))
    }
}

#[axum::debug_handler]
pub async fn rest_client_proxy_allow(
    State(app_state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
) -> Result<impl IntoResponse, AppError> {
    Ok(Json(json! {is_proxy_allow(&req, &app_state, addr) }).into_response())
}

fn is_proxy_allow(req: &Request, app_state: &AppState, client_addr: SocketAddr) -> bool {
    let client_ip = resolve_request_ip(req.headers(), client_addr);
    app_state.rest_client_proxy_allow_ips.contains(&client_ip)
}

fn remove_base_cookie(headers: &mut HeaderMap) {
    let cookies = headers
        .get_all(header::COOKIE)
        .into_iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|cookie| Cookie::parse_encoded(cookie.to_owned()).ok());

    let new_cookies: String = cookies
        .filter(|c| c.name() != RC_BASE_URL_COOKIE_NAME)
        .map(|c| c.encoded().to_string())
        .collect::<Vec<String>>()
        .join(";");

    headers.remove(header::COOKIE);
    if !new_cookies.is_empty()
        && let Ok(header_value) = new_cookies.parse::<HeaderValue>()
    {
        headers.append(header::COOKIE, header_value);
    }
}

fn replace_cookies_domain(headers: &mut HeaderMap) {
    let set_cookies = headers
        .get_all(header::SET_COOKIE)
        .into_iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|cookie| Cookie::parse_encoded(cookie.to_owned()).ok());

    let mut new_set_cookies = Vec::new();
    for cookie in set_cookies {
        let mut new_cookie = cookie.clone();
        if new_cookie.domain().is_some() {
            // Strip the Domain attribute so the browser keeps the cookie host-only for
            // the preview origin; `set_domain("")` would serialize an empty `Domain=`.
            new_cookie.unset_domain();
        }
        new_set_cookies.push(new_cookie);
    }

    headers.remove(header::SET_COOKIE);
    for cookie in new_set_cookies.iter() {
        if let Ok(header_value) = cookie.encoded().to_string().parse::<HeaderValue>() {
            headers.append(header::SET_COOKIE, header_value);
        }
    }
}

fn normalize_query(query: Option<&str>) -> Option<String> {
    query.map(|query| {
        query
            .split("&")
            .filter(|param| {
                !param.starts_with(&format!("{}=", RC_SRC_URL_PARAM_NAME))
                    && !param.starts_with(&format!("{}=", RC_REQ_DATA_PARAM_NAME))
            })
            .collect::<Vec<&str>>()
            .join("&")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_origin_keeps_non_default_port() {
        assert_eq!(
            base_origin(&Url::parse("http://example.com:8080").unwrap()),
            "http://example.com:8080"
        );
        assert_eq!(base_origin(&Url::parse("https://example.com").unwrap()), "https://example.com");
        assert_eq!(
            base_origin(&Url::parse("https://example.com:443").unwrap()),
            "https://example.com"
        );
        assert_eq!(base_origin(&Url::parse("http://127.0.0.1:3005").unwrap()), "http://127.0.0.1:3005");
    }

    #[test]
    fn normalize_query_drops_proxy_params() {
        let normalized =
            normalize_query(Some(&format!("a=1&{RC_SRC_URL_PARAM_NAME}=http://x&b=2"))).unwrap();
        assert_eq!(normalized, "a=1&b=2");
        assert_eq!(normalize_query(None), None);
    }
}
