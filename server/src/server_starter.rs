use std::net::SocketAddr;
use std::thread;

use anyhow::anyhow;
use leptos::prelude::*;
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, FmtSubscriber};

use crate::app_router::build_app_router::build_app_router;
use crate::app_router::dump_receiver::start_dump_receiver;

pub async fn start_axum_server(
    custom_addr: Option<SocketAddr>,
    remote_server_url: Option<String>,
    _database_url: Option<String>,
    rc_max_content_length: u64,
    rest_client_proxy_allow_ips: Vec<String>,
    no_cache: bool,
    secrets: Option<crate::common::secrets::Secrets>,
) -> anyhow::Result<()> {
    let subscriber = FmtSubscriber::builder()
        .with_ansi(true)
        //.with_file(true)
        .with_line_number(true)
        // Apply the EnvFilter to use RUST_LOG
        .with_env_filter(EnvFilter::from_default_env())
        .finish();

    tracing::subscriber::set_global_default(subscriber)?;

    match thread::available_parallelism() {
        Ok(n) => info!("Available parallelism: {}", n),
        Err(e) => error!("Error getting parallelism: {}", e),
    }

    let mut conf = get_configuration(None)?;
    let addr = match custom_addr {
        Some(custom_addr) => custom_addr,
        None => conf.leptos_options.site_addr,
    };
    conf.leptos_options.site_addr = addr;

    info!("conf={:?}", conf);

    let pool = match _database_url {
        #[cfg(feature = "db")]
        Some(database_url) => {
            Some(crate::db::create_pool(database_url).await) 
        },
        _ => None,
    };
    
    let (dump_handle, dump_port) =
        start_dump_receiver().await.map_err(|err| anyhow!("Cant start dump receiver: {}", err))?;

    let app = build_app_router(
        conf,
        pool,
        remote_server_url,
        dump_port,
        rc_max_content_length,
        rest_client_proxy_allow_ips,
        no_cache,
        secrets,
    )
    .await?;
    info!("listening on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;

    // Stop accepting connections on Ctrl+C / SIGTERM, let the in-flight requests finish
    // and only then drop the listeners so the ports are released before the process exits.
    let serve_result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await;

    dump_handle.abort();
    let _ = dump_handle.await;
    info!("server stopped, ports released");

    serve_result.map_err(|err| anyhow!(err))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            error!("Failed to listen for Ctrl+C: {}", err);
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => {
                error!("Failed to listen for SIGTERM: {}", err);
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    info!("shutdown signal received, stopping the server...");
}
