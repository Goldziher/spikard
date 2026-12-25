//! Runs workloads in which each connection sends messages and waits for the answers.

use std::sync::Arc;

use tokio::sync::{Barrier, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};

use crate::client::TIMEOUT;
use crate::stream::connection::{BoxError, CONNECTING, Pace};
use crate::stream::driver::metered;
use crate::stream::tally::Tally;
use crate::stream::{CallPlan, Observation};

/// Open all connections with `open`, and then let `talk` use each of them for the duration of the plan.
pub(super) async fn run<C, Open, Opening, Talk, Talking>(plan: CallPlan, open: Open, talk: Talk) -> Observation
where
    C: Send + 'static,
    Open: Fn() -> Opening + Clone + Send + 'static,
    Opening: Future<Output = Result<C, BoxError>> + Send + 'static,
    Talk: Fn(C, u32, Pace) -> Talking + Clone + Send + 'static,
    Talking: Future<Output = Tally> + Send + 'static,
{
    let connections = usize::try_from(plan.connections).unwrap_or(usize::MAX);
    let connecting = Arc::new(Semaphore::new(CONNECTING));
    let start = Arc::new(Barrier::new(connections + 1));
    let mut tasks = JoinSet::new();
    for index in 0..plan.connections {
        let (open, talk) = (open.clone(), talk.clone());
        let (connecting, start) = (Arc::clone(&connecting), Arc::clone(&start));
        tasks.spawn(async move {
            let connection = {
                // The semaphore is never closed, so that this always waits for a turn.
                let _turn = connecting.acquire().await;
                timeout(TIMEOUT, open()).await
            };
            start.wait().await;
            let problem = match connection {
                Ok(Ok(connection)) => {
                    let pace = Pace::new(Instant::now(), plan.duration, plan.rate, index, plan.connections);
                    return talk(connection, index, pace).await;
                }
                Ok(Err(error)) => format!("cannot connect: {error}"),
                Err(_) => "cannot connect in time".to_string(),
            };
            let mut tally = Tally::default();
            tally.unexpected(problem, 1);
            tally
        });
    }

    start.wait().await;
    let started = Instant::now();
    let (tally, driver) = metered(async move {
        let mut tally = Tally::default();
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok(connection) => tally.merge(connection),
                Err(error) => tally.unexpected(format!("a connection failed: {error}"), 1),
            }
        }
        tally
    })
    .await;
    Observation {
        tally,
        duration: started.elapsed(),
        cleanup: None,
        driver,
    }
}
