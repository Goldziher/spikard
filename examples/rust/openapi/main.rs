//! Serves the project that `spikard generate openapi` wrote. The handlers are in `api/handlers.rs`.

#[allow(
    unused,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    reason = "the program does not use the generated client, and the lints of this workspace are not those of the generator"
)]
#[rustfmt::skip]
mod api;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let config = spikard::ServerConfig::builder().port(port).build()?;
    api::handlers::app()?.config(config).run().await?;
    Ok(())
}
