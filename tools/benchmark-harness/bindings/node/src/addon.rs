//! The handler bridge of the Node binding, for the benches in `crates/spikard-node/benches`.

use binding_conversion::{CASES, Case, Options, Pair};
use napi::bindgen_prelude::{Either, Promise};
use napi::threadsafe_function::ThreadsafeFunction;
use napi_derive::napi;
use spikard_node_bridge::service::{HandlerBridge, HandlerReturn};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::runtime::Handle;

fn to_napi(error: impl std::fmt::Display) -> napi::Error {
    napi::Error::from_reason(error.to_string())
}

/// One case, checked. A call resolves when the response is back.
#[napi]
pub struct Conversion {
    pair: Pair,
}

#[napi]
impl Conversion {
    /// Calls the JavaScript handler through the bridge.
    #[napi]
    pub async fn bridge(&self) -> napi::Result<()> {
        self.pair.bridge.call().await.map_err(to_napi)
    }

    /// Calls the same handler written in Rust.
    #[napi]
    pub async fn direct(&self) -> napi::Result<()> {
        self.pair.direct.call().await.map_err(to_napi)
    }
}

/// Checks both handlers of a case, which needs the event loop, so this cannot be a constructor.
#[napi]
pub async fn prepare(
    case: String,
    handler: ThreadsafeFunction<serde_json::Value, Either<Promise<HandlerReturn>, HandlerReturn>>,
) -> napi::Result<Conversion> {
    let case: Case = case.parse().map_err(to_napi)?;
    let pair = Pair::prepare(case, Arc::new(HandlerBridge::new(handler)))
        .await
        .map_err(to_napi)?;
    Ok(Conversion { pair })
}

/// The names of the cases.
#[napi]
pub fn cases() -> Vec<String> {
    CASES.iter().map(ToString::to_string).collect()
}

/// Runs the criterion benchmarks and resolves to the ids of those that ran. The event loop stays free for
/// the handler.
#[napi]
pub async fn run(
    handler: ThreadsafeFunction<serde_json::Value, Either<Promise<HandlerReturn>, HandlerReturn>>,
    output: String,
    smoke: bool,
) -> napi::Result<Vec<String>> {
    let bridge: Arc<dyn spikard::Handler> = Arc::new(HandlerBridge::new(handler));
    let runtime = Handle::current();
    let options = Options {
        smoke,
        output: PathBuf::from(output),
    };
    tokio::task::spawn_blocking(move || binding_conversion::run("node", &bridge, &runtime, &options))
        .await
        .map_err(to_napi)?
        .map_err(to_napi)
}
