use adventure_sheets::{config, db, routes, services::auth};
use axum::{Router, extract::DefaultBodyLimit};
use tokio::net::TcpListener;
use tower_http::{
    CompressionLevel, compression::CompressionLayer, cors::CorsLayer, trace::TraceLayer,
};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

/// Resolves when the host asks the server to stop. Without this, a container
/// ignores SIGTERM and is killed in the middle of a request.
async fn stop_requested() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("cannot listen for SIGTERM");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    tracing::info!("Stopping");
}

/// `adventure_sheets set-login <email> <new-email>`: gives an account a new
/// email and password, read from the first line of stdin.
async fn set_login(args: &[String]) -> Result<(), String> {
    let [email, new_email] = args else {
        return Err("usage: adventure_sheets set-login <email> <new-email>".into());
    };
    let mut password = String::new();
    std::io::stdin()
        .read_line(&mut password)
        .map_err(|e| e.to_string())?;
    let password = password.trim_end_matches(['\r', '\n']);

    let url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set")?;
    let pool = db::create_pool(&url).await;
    auth::set_login(&pool, email, new_email, password)
        .await
        .map_err(|e| e.to_string())
}

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some((command, rest)) = args.split_first() {
        let result = match command.as_str() {
            "set-login" => set_login(rest).await,
            other => Err(format!("unknown command: {other}")),
        };
        if let Err(e) = result {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }

    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()),
        ))
        .with(tracing_subscriber::fmt::layer())
        .init();

    let config = config::Config::from_env();
    let pool = db::create_pool(&config.database_url).await;

    // Run migrations automatically
    db::run_migrations(&pool).await;

    let state = db::AppState {
        db: pool,
        config: config.clone(),
    };

    let app = Router::new()
        .nest("/api/v1", routes::all_routes(&state))
        .with_state(state.clone())
        .layer(CorsLayer::permissive())
        .layer(DefaultBodyLimit::max(5 * 1024 * 1024)) // 5mb
        .layer(CompressionLayer::new().quality(CompressionLevel::Fastest))
        .layer(TraceLayer::new_for_http());

    let addr = format!("0.0.0.0:{}", state.config.port);
    let listener = TcpListener::bind(&addr).await.unwrap();
    tracing::info!("Listening on {}", addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(stop_requested())
        .await
        .unwrap();
}
