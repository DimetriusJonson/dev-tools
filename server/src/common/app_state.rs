use axum::extract::FromRef;
use leptos::prelude::LeptosOptions;

use crate::common::secrets::Secrets;
use crate::db::DbPool;

#[derive(FromRef, Clone)]
pub struct AppState {
    pub leptos_options: LeptosOptions,
    pub pool: Option<DbPool>,
    pub remote_server_url: Option<String>,
    pub dump_port: u16,
    pub max_content_length: u64,
    pub rest_client_proxy_allow_ips: Vec<String>,
    pub no_cache: bool,
    /// Supply of secure variable values; `None` on a shared web server, where secrets
    /// must not exist at all.
    pub secrets: Option<Secrets>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("leptos_options", &self.leptos_options)
            .field("pool", &self.pool)
            .field("remote_server_url", &self.remote_server_url)
            .field("dump_port", &self.dump_port)
            .field("max_content_length", &self.max_content_length)
            .field("rest_client_proxy_allow_ips", &self.rest_client_proxy_allow_ips)
            .field("no_cache", &self.no_cache)
            .field("secrets", &self.secrets)
            .finish()
    }
}
