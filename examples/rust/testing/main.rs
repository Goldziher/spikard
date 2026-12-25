//! An application built by a function, so that tests can call it in process.

mod app;

use spikard::ServerConfig;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let config = ServerConfig::builder().port(port).build()?;
    app::build_app()?.config(config).run().await?;
    Ok(())
}
