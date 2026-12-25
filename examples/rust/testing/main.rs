//! An application built by a function, so that tests can call it in process.

mod app;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::build_app()?.run().await?;
    Ok(())
}
