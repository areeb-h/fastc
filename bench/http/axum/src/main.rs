//! The benchmark app in axum: /plaintext, /json, /db?id=N, /typed and POST /orders.
use std::cell::RefCell;
use std::collections::HashMap;

use axum::{extract::Query, http::StatusCode, response::IntoResponse, routing::{get, post}, Json, Router};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
struct Item {
    #[allow(dead_code)]
    sku: String,
    qty: i64,
    price_cents: i64,
}

#[derive(Deserialize)]
struct Order {
    id: i64,
    #[allow(dead_code)]
    customer: String,
    items: Vec<Item>,
    #[allow(dead_code)]
    note: Option<String>,
}

#[derive(Serialize)]
struct Total {
    id: i64,
    items: usize,
    total_cents: i64,
}

async fn orders(Json(o): Json<Order>) -> Json<Total> {
    Json(Total { id: o.id, items: o.items.len(), total_cents: o.items.iter().map(|it| it.qty * it.price_cents).sum() })
}

#[derive(Serialize)]
struct Message {
    message: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct World {
    id: i64,
    random_number: i64,
}

thread_local! {
    // One read-only connection per worker thread, like Fiber's pool and
    // fastc's single connection.
    static DB: RefCell<Connection> = RefCell::new(
        Connection::open_with_flags("bench.db", OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open bench.db"),
    );
}

async fn sleep() -> &'static str {
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    "Hello, World!"
}

async fn plaintext() -> &'static str {
    "Hello, World!"
}

async fn json() -> Json<Message> {
    Json(Message { message: "Hello, World!" })
}

async fn db(Query(q): Query<HashMap<String, String>>) -> axum::response::Response {
    let Some(id) = q.get("id").and_then(|s| s.parse::<i64>().ok()) else {
        return (StatusCode::BAD_REQUEST, "id must be a number").into_response();
    };
    let found = DB.with(|c| {
        c.borrow()
            .prepare_cached("SELECT randomNumber FROM world WHERE id = ?")
            .and_then(|mut s| s.query_row([id], |r| r.get::<_, i64>(0)).optional())
    });
    match found {
        Ok(Some(n)) => Json(World { id, random_number: n }).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no row").into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

fn main() {
    let workers: usize = std::env::var("WORKERS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let port = std::env::var("PORT").unwrap_or_else(|_| "8080".into());
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(async {
            let app = Router::new()
                .route("/plaintext", get(plaintext))
                .route("/sleep", get(sleep))
                .route("/json", get(json))
                .route("/db", get(db))
                .route("/typed", get(json))
                .route("/orders", post(orders));
            let listener = tokio::net::TcpListener::bind(format!("127.0.0.1:{port}")).await.expect("bind");
            axum::serve(listener, app).await.expect("serve");
        });
}
