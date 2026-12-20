use quench_auth::domain::auth::UserDb;
use quench_auth::domain::jwt::JwtConfig;
use quench_auth::domain::session::SessionDb;
use quench_auth::http::domain::sso_client::SsoConfig;
use quench_http::prelude::*;
use quench_starter::common::db::DbWrapper;
use quench_starter::common::routes::normalize_base_path;
use quench_starter::common::wait::{gatehouse_health_url, wait_for_services};
use quench_starter::http::middleware::security_headers::SecurityHeaders;
use quench_starter::http::serve_app;
use scriptorium_service::domain::jobs::Jobs;
use scriptorium_service::domain::metadata::{self, Sources};
use scriptorium_service::{domain::scan, routers};
use std::sync::Arc;
use std::time::Duration;

#[tokio::main]
async fn main() -> std::io::Result<()> {
    quench_starter::logging::init();
    quench_log::info!("Scriptorium service starting");

    let base_path = normalize_base_path(&quench_core::env::get_or("BASE_PATH", "/"));
    quench_log::info!("Server initialized with BASE_PATH: {base_path}");

    let db_wrapper = DbWrapper::init_env().await;
    let jwt_config = JwtConfig::init().await;
    let sso_config = SsoConfig::init();
    let user_db = UserDb::init(db_wrapper.db.clone()).await;
    let session_db = SessionDb::from_env().await.expect("session store");

    let health_state = quench_starter::common::health::HealthState::live();
    let gatehouse_health_url = gatehouse_health_url();
    health_state.spawn_ready_when(async move {
        wait_for_services("scriptorium-service", vec![gatehouse_health_url.as_str()]).await;
    });

    // Read the books folder at start, and again every SCAN_INTERVAL_SECS (0 = never again).
    let scanning = db_wrapper.db.clone();
    let every: u64 = quench_core::env::get_or("SCAN_INTERVAL_SECS", "900")
        .parse()
        .unwrap_or(900);
    tokio::spawn(async move {
        loop {
            match scan::run(&scanning).await {
                Ok(report) => quench_log::info!(
                    "scanned the books folder: {} books, {} files, {} missing",
                    report.books,
                    report.files,
                    report.missing
                ),
                Err(error) => quench_log::error!("scanning the books folder failed: {error}"),
            }
            if every == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_secs(every)).await;
        }
    });

    // The metadata sync (photos and covers from Open Library and Wikipedia) runs when asked for, and every
    // METADATA_SYNC_INTERVAL_SECS if that is set (0, the default, never).
    let jobs = Jobs::default();
    let syncing = (db_wrapper.db.clone(), jobs.clone());
    let sync_every: u64 = quench_core::env::get_or("METADATA_SYNC_INTERVAL_SECS", "0")
        .parse()
        .unwrap_or(0);
    if sync_every > 0 {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(sync_every)).await;
                let (db, jobs) = (syncing.0.clone(), &syncing.1);
                if !jobs.start("metadata", move |log| async move {
                    metadata::run(&db, &Sources::from_env(), false, &log).await
                }) {
                    quench_log::info!("metadata sync: another job is running, skipped");
                }
            }
        });
    }

    let container = ContainerBuilder::new()
        .provide(db_wrapper.db.clone())
        .provide(jobs)
        .provide(health_state)
        .provide(jwt_config.clone())
        .provide(sso_config)
        .provide_arc(user_db)
        .provide_arc(session_db)
        .build()
        .await
        .unwrap_or_else(|e| panic!("dependency graph failed to resolve: {e}"));
    let container = Arc::new(container);

    routers::api::register_routes();
    routers::ui::register_routes();

    let app = quench_starter::http::discover_and_mount(base_path.clone());
    let app = routers::api::wrap_auth(app, jwt_config, &base_path);
    let app = wrap(app, SecurityHeaders);

    serve_app("scriptorium-service", app, container).await
}
