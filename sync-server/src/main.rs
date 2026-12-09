use onememo_sync_server::config::ServerConfig;
use onememo_sync_server::create_app;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = ServerConfig::from_env().expect("failed to load sync-server configuration");
    let bind_addr = config.bind_addr.clone();
    let allow_register = config.allow_register;
    let invite_required = config.invite_code.is_some();

    let app = create_app(config).expect("failed to initialize sync-server");
    let listener = TcpListener::bind(&bind_addr)
        .await
        .expect("failed to bind TCP listener");

    tracing::info!(
        addr = %bind_addr,
        allow_register,
        invite_required,
        "oneMemo sync-server listening"
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("sync-server exited unexpectedly");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("received shutdown signal, gracefully stopping sync-server");
}
