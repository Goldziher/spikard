//! Serves the project that `spikard generate asyncapi` wrote. The handlers are in `api/handlers.rs`.

use spikard::ServerConfig;

#[allow(
    unused,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    reason = "the lints of this workspace are not those of the generator"
)]
#[rustfmt::skip]
mod api;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let app = api::handlers::app()?.config(ServerConfig::builder().port(port).build()?);
    app.run().await?;
    Ok(())
}
