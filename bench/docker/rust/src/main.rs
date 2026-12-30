use axum::{Json, Router, extract::Path, http::StatusCode, routing::get};
use tokio::signal::unix::{SignalKind, signal};

#[derive(serde::Serialize)]
struct Greeting {
    message: String,
}

#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/hello/{name}", get(|Path(name): Path<String>| async move { Json(Greeting { message: format!("Hello, {name}!") }) }))
        .route("/healthz", get(|| async { StatusCode::NO_CONTENT }));
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await.unwrap();
    let mut term = signal(SignalKind::terminate()).unwrap();
    axum::serve(listener, app).with_graceful_shutdown(async move { term.recv().await; }).await.unwrap();
}
