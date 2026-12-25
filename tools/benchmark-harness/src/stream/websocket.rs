//! Sends messages over many WebSocket connections and compares each echo with what was sent.

use std::net::SocketAddr;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::time::{Instant, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, client_async};

use crate::client::TIMEOUT;
use crate::stream::connection::{BoxError, Pace, connect};
use crate::stream::tally::Tally;
use crate::stream::{CallPlan, Echo, Observation, calls};

const PATH: &str = "/streams/websocket";

pub(super) async fn run(plan: CallPlan, address: SocketAddr) -> Observation {
    calls::run(
        plan,
        move || open(address),
        move |socket, index, pace| talk(plan, socket, index, pace),
    )
    .await
}

async fn open(address: SocketAddr) -> Result<WebSocketStream<TcpStream>, BoxError> {
    let stream = connect(address, None).await?;
    let (socket, _response) = client_async(format!("ws://{address}{PATH}"), stream).await?;
    Ok(socket)
}

async fn talk(plan: CallPlan, mut socket: WebSocketStream<TcpStream>, index: u32, pace: Pace) -> Tally {
    let mut tally = Tally::default();
    let mut number = 0;
    while let Some(due) = pace.wait_for(number).await {
        let sent = Echo::new(index, u64::from(number), plan.message_bytes);
        number += 1;
        tally.requests += 1;
        let answer = timeout(TIMEOUT, exchange(&mut socket, &sent)).await;
        match answer {
            Ok(Ok(echo)) if echo == sent => {
                tally.latency(Instant::now() - due);
                tally.messages += 1;
            }
            Ok(Ok(_)) => tally.unexpected("an echo is not what was sent", 1),
            // The next message would not get its own answer either.
            Ok(Err(error)) => {
                tally.unexpected(error.to_string(), 1);
                break;
            }
            Err(_) => {
                tally.unexpected("no echo in time", 1);
                break;
            }
        }
    }
    // The run is over, so that a socket the app has closed already is no error.
    let _ = timeout(TIMEOUT, socket.close(None)).await;
    tally
}

async fn exchange(socket: &mut WebSocketStream<TcpStream>, message: &Echo) -> Result<Echo, BoxError> {
    socket.send(Message::text(serde_json::to_string(message)?)).await?;
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(text.as_str()).map_err(|_| "an echo is not the expected JSON".into());
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(_)) => return Err("a message is not a text".into()),
            Some(Err(error)) => return Err(error.into()),
            None => return Err("the app closed a socket".into()),
        }
    }
}
