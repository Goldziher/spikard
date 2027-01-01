//! Work that goes on after the response, in a Tokio task.

mod app;

use spikard::ServerConfig;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT").map_or(Ok(8000), |port| port.parse::<u16>())?;
    let config = ServerConfig::builder().port(port).build()?;

    let (done, mut finished) = mpsc::channel(16);
    // Take the IDs of the finished reports, so that the channel does not fill up.
    tokio::spawn(async move { while finished.recv().await.is_some() {} });

    app::build_app(done)?.config(config).run().await?;
    Ok(())
}
