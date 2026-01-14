mod bot;

use axum::{body::Body, extract::State, http::Request, response::IntoResponse, Extension, Router};
use bot_rust_quiz::app::*;
use bot_rust_quiz::quiz::store::SessionStore;
use leptos::*;
use leptos_axum::{generate_route_list, LeptosRoutes};
use teloxide::prelude::*;
use tokio::net::TcpListener;
use tower::util::ServiceExt;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    log::info!("Starting Bot...");

    // 1. Initialize Bot & Store
    // TELOXIDE_TOKEN must be set in env
    let bot = Bot::from_env();
    let session_store = SessionStore::new();

    // 2. Leptos Config
    let conf = get_configuration(None).await.unwrap();
    let leptos_options = conf.leptos_options;
    let addr = leptos_options.site_addr;
    let routes = generate_route_list(App);

    // Load questions from KDL
    let questions = match bot_rust_quiz::quiz::loader::load_questions("questions.kdl") {
        Ok(q) => {
            log::info!("Loaded {} questions from KDL", q.len());
            std::sync::Arc::new(q)
        }
        Err(e) => {
            log::error!("Failed to load questions: {}", e);
            panic!("Failed to load questions: {}", e);
        }
    };

    // 3. Setup Router
    let app = Router::new()
        .leptos_routes(&leptos_options, routes, App)
        .route(
            "/api/*fn_name",
            axum::routing::get(leptos_axum::handle_server_fns).post(leptos_axum::handle_server_fns),
        )
        .fallback(file_and_error_handler)
        .with_state(leptos_options)
        .layer(Extension(bot.clone()))
        .layer(Extension(session_store.clone()))
        .layer(Extension(questions));

    log::info!("Web Server listening on {}", addr);
    let listener = TcpListener::bind(addr).await.unwrap();

    // 4. Run both
    let bot_handle = bot::run_bot(bot, session_store.clone());
    let server_handle = axum::serve(listener, app);

    tokio::select! {
        _ = bot_handle => log::info!("Bot stopped"),
        _ = server_handle => log::info!("Server stopped"),
    }
}

async fn file_and_error_handler(
    uri: axum::http::Uri,
    State(options): State<LeptosOptions>,
    req: Request<Body>,
) -> axum::response::Response {
    let root = options.site_root.clone();
    let res = get_static_file(uri.clone(), &root)
        .await
        .unwrap_or_else(|_| {
            axum::response::Response::builder()
                .status(axum::http::StatusCode::NOT_FOUND)
                .body(Body::from("Not Found"))
                .unwrap()
        });

    if res.status() == axum::http::StatusCode::OK {
        res.into_response()
    } else {
        let handler = leptos_axum::render_app_to_stream(options.to_owned(), App);
        handler(req).await.into_response()
    }
}

async fn get_static_file(
    uri: axum::http::Uri,
    root: &str,
) -> Result<axum::response::Response<axum::body::Body>, (axum::http::StatusCode, String)> {
    let req = axum::http::Request::builder()
        .uri(uri.clone())
        .body(axum::body::Body::empty())
        .unwrap();
    // Use tower_http::services::ServeDir to handle file serving
    use tower_http::services::ServeDir;
    let service = ServeDir::new(root);
    let res = service.oneshot(req).await;
    match res {
        Ok(res) => Ok(res.into_response()),
        Err(err) => Err((
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            err.to_string(),
        )),
    }
}
