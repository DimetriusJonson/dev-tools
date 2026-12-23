use axum::body::Body as AxumBody;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::response::Response as AxumResponse;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, middleware};
use http::Uri;
use leptos::prelude::*;
use tower::ServiceExt;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::app_router::global_vars_router::{
    secret_delete_handler, secret_rename_handler, secret_reveal_handler, secret_set_handler,
    secret_support_handler,
};
use crate::app_router::index_router::index_handler;
use crate::app_router::json_format_router::format_json_handler;
use crate::app_router::rest_client_proxy_router::{
    rest_client_proxy_allow, rest_client_proxy_middleware,
};
use crate::app_router::rest_client_router::{
    rest_client_attachment_download_handler, rest_client_send_handler,
};
use crate::app_router::share_file_router::{
    share_file_custom_servers_handler, share_file_download, share_file_info,
    share_file_info_ex_handler, share_file_upload,
};
use crate::app_router::share_local_file_router::{
    share_local_file_download, share_local_file_info, share_local_file_upload,
};
use crate::app_router::test_json_router::test_json_handler;
use crate::app_router::xml_format_router::format_xml_handler;
use crate::common::app_error::AppError;
use crate::common::app_state::AppState;
use crate::common::secrets::Secrets;
use crate::db::DbPool;

pub async fn build_app_router(
    conf_file: ConfFile,
    pool: Option<DbPool>,
    remote_server_url: Option<String>,
    dump_port: u16,
    rc_max_content_length: u64,
    rest_client_proxy_allow_ips: Vec<String>,
    no_cache: bool,
    secrets: Option<Secrets>,
) -> anyhow::Result<Router> {
    let leptos_options = conf_file.leptos_options;

    let app_state = AppState {
        leptos_options: leptos_options.clone(),
        pool: pool.clone(),
        remote_server_url,
        dump_port,
        max_content_length: rc_max_content_length,
        rest_client_proxy_allow_ips,
        no_cache,
        secrets,
    };

    let leptos_paths = vec![
        "/urlEncoder",
        "/json",
        "/share_file",
        "/share_file/view",
        "/compare",
        "/rest_client",
        "/rest_client_info",
        "/wsdl",
        "/global_vars",
    ];

    let mut app_routes = Router::new()
        .route("/", get(index_handler))
        .route("/index.html", get(index_handler))
        .route("/rest_client_send", post(rest_client_send_handler))
        .route("/global_vars_secret_support", get(secret_support_handler))
        .route("/global_vars_secret_reveal", post(secret_reveal_handler))
        .route("/global_vars_secret_set", post(secret_set_handler))
        .route("/global_vars_secret_delete", post(secret_delete_handler))
        .route("/global_vars_secret_rename", post(secret_rename_handler))
        .route("/rest_client_proxy_allow", get(rest_client_proxy_allow))
        .route("/rest_client_attachment_download", post(rest_client_attachment_download_handler))
        .route("/format_xml", post(format_xml_handler))
        .route("/format_json", post(format_json_handler))
        .route("/share_local_file_upload", post(share_local_file_upload))
        .route("/share_file_upload", post(share_file_upload))
        .route("/share_file_download", get(share_file_download))
        .route("/share_file_info", get(share_file_info))
        .route("/share_file_custom_servers", get(share_file_custom_servers_handler))
        .route("/share_file_info_ex", get(share_file_info_ex_handler))
        .route("/share_local_file_info", get(share_local_file_info))
        .route("/share_local_file_download", get(share_local_file_download))
        .route("/test_json", get(test_json_handler));

    for path in &leptos_paths {
        app_routes = app_routes.route(path, get(index_handler));
    }

    let app = app_routes
        .fallback(file_and_error_handler)
        // Applied after every route (and the fallback) is registered: `Router::layer`
        // only wraps routes that exist at the call site, so a layer placed mid-chain
        // would silently skip later routes. Kept inside the proxy middleware below,
        // which reads request bodies itself with an explicit unlimited size.
        .layer(DefaultBodyLimit::disable())
        .layer(CompressionLayer::new().gzip(true))
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn_with_state(
            app_state.clone(),
            move |app_state, connect_info, req, next| {
                rest_client_proxy_middleware(
                    app_state,
                    connect_info,
                    leptos_paths.clone(),
                    req,
                    next,
                )
            },
        ))
        .with_state(app_state);

    Ok(app)
}

pub async fn file_and_error_handler(uri: Uri, State(app_state): State<AppState>) -> AxumResponse {
    let root = app_state.leptos_options.site_root.clone();
    get_static_file(uri.clone(), &root, app_state.no_cache).await.into_response()
}

async fn get_static_file(
    uri: Uri,
    root: &str,
    no_cache: bool,
) -> Result<Response<AxumBody>, AppError> {
    let req = Request::builder().uri(uri.clone()).body(AxumBody::empty())?;
    // `oneshot` is infallible (`Infallible` error type), so there is no error to map.
    let mut response = ServeDir::new(root).oneshot(req).await.unwrap_or_else(|err| match err {});
    if no_cache {
        response
            .headers_mut()
            .insert("Cache-Control", "no-cache, no-store, must-revalidate".parse()?);
        response.headers_mut().insert("Pragma", "no-cache".parse()?);
        response.headers_mut().insert("Expires", "0".parse()?);
    }
    Ok(response.map(AxumBody::new))
}
