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
    api::handlers::app()?.run().await?;
    Ok(())
}
