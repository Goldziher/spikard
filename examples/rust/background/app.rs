// region: app
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::json;
use spikard::{App, AppError, HttpResponse, RequestContext, post};
use tokio::sync::mpsc;
use tokio::time::{Duration, sleep};

#[derive(Deserialize)]
struct Report {
    id: u32,
}

/// `POST /reports` answers `202` without waiting. A Tokio task does the work and then sends the ID to `done`.
pub fn build_app(done: mpsc::Sender<u32>) -> Result<App, AppError> {
    let mut app = App::new();

    app.route(post("/reports"), move |ctx: RequestContext| {
        let done = done.clone();
        async move {
            let Report { id } = ctx.json()?;
            tokio::spawn(async move {
                // The work of the task goes here.
                sleep(Duration::from_millis(100)).await;
                // The send fails only when nothing receives any more.
                let _ = done.send(id).await;
            });
            Ok(HttpResponse::json(json!({ "queued": id })).with_status(StatusCode::ACCEPTED))
        }
    })?;

    Ok(app)
}
// endregion
