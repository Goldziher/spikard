//! Calls a JSON-RPC method that returns its parameters, one call or a batch in each request.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use http::{Request, StatusCode, header};
use http_body_util::{BodyExt, Full};
use serde_json::{Value, json};
use tokio::time::{Instant, timeout};

use crate::client::TIMEOUT;
use crate::stream::connection::{BoxError, Connection, Pace};
use crate::stream::tally::Tally;
use crate::stream::{CallPlan, Echo, Observation, calls};

const PATH: &str = "/rpc";
const METHOD: &str = "echo";

pub(super) async fn run(plan: CallPlan, address: SocketAddr) -> Observation {
    calls::run(
        plan,
        move || Connection::open(address, None),
        move |connection, index, pace| call(plan, connection, index, pace),
    )
    .await
}

async fn call(plan: CallPlan, mut connection: Connection, index: u32, pace: Pace) -> Tally {
    let mut tally = Tally::default();
    let mut number = 0;
    while let Some(due) = pace.wait_for(number).await {
        let calls = parameters(plan, index, number);
        number += 1;
        tally.requests += 1;
        match timeout(TIMEOUT, exchange(&mut connection, &calls, plan.batch.is_some())).await {
            Ok(Ok(answer)) => {
                let latency = Instant::now() - due;
                let problems = problems(&calls, &answer);
                if problems.is_empty() {
                    tally.latency(latency);
                    tally.messages += calls.len() as u64;
                }
                for problem in problems {
                    tally.unexpected(problem, 1);
                }
            }
            // The connection may still hold a part of the answer.
            Ok(Err(error)) => {
                tally.unexpected(error.to_string(), 1);
                break;
            }
            Err(_) => {
                tally.unexpected("no answer in time", 1);
                break;
            }
        }
    }
    tally
}

/// The parameters of each call of a request, by the id of the call. No two calls of a connection share one.
fn parameters(plan: CallPlan, index: u32, request: u32) -> BTreeMap<u64, Value> {
    let calls = plan.batch.unwrap_or(1);
    (0..calls)
        .map(|call| {
            let id = u64::from(request) * u64::from(calls) + u64::from(call);
            (id, json!(Echo::new(index, id, plan.message_bytes)))
        })
        .collect()
}

async fn exchange(
    connection: &mut Connection,
    calls: &BTreeMap<u64, Value>,
    batch: bool,
) -> Result<Vec<Value>, BoxError> {
    let mut messages: Vec<Value> = calls
        .iter()
        .map(|(id, parameters)| json!({ "jsonrpc": "2.0", "method": METHOD, "params": parameters, "id": id }))
        .collect();
    let body = match messages.pop() {
        Some(message) if !batch => message,
        last => {
            messages.extend(last);
            Value::Array(messages)
        }
    };
    let request = Request::post(PATH)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::from(body.to_string()))?;
    let response = connection.send(request).await?;
    let status = response.status();
    let body = response.into_body().collect().await?.to_bytes();
    if status != StatusCode::OK {
        return Err(format!("status {}", status.as_u16()).into());
    }
    match (batch, serde_json::from_slice(&body)?) {
        (true, Value::Array(answers)) => Ok(answers),
        (false, answer @ Value::Object(_)) => Ok(vec![answer]),
        _ => Err("a batch was answered as a single call, or the other way round".into()),
    }
}

/// What is wrong with the answers to the calls. The specification allows them in any order.
fn problems(calls: &BTreeMap<u64, Value>, answers: &[Value]) -> Vec<String> {
    let mut open = calls.clone();
    let mut problems = Vec::new();
    for answer in answers {
        let Some(parameters) = answer["id"].as_u64().and_then(|id| open.remove(&id)) else {
            problems.push("an answer to no open call".to_string());
            continue;
        };
        if let Some(error) = answer.get("error") {
            problems.push(format!("a call failed with code {}", error["code"]));
        } else if answer["jsonrpc"] != "2.0" || answer["result"] != parameters {
            problems.push("a result is not the parameters of its call".to_string());
        }
    }
    problems.extend(open.keys().map(|_| "a call has no answer".to_string()));
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: CallPlan = CallPlan {
        connections: 1,
        message_bytes: 2,
        rate: None,
        batch: Some(2),
        duration: std::time::Duration::ZERO,
    };

    fn answer(id: u64, number: u64) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "result": Echo::new(0, number, 2) })
    }

    #[test]
    fn should_accept_the_answers_in_any_order() {
        let calls = parameters(PLAN, 0, 3);
        assert_eq!(calls.keys().copied().collect::<Vec<_>>(), [6, 7]);
        assert_eq!(problems(&calls, &[answer(7, 7), answer(6, 6)]), Vec::<String>::new());
    }

    #[test]
    fn should_notice_missing_repeated_and_wrong_answers() {
        let calls = parameters(PLAN, 0, 3);
        assert_eq!(problems(&calls, &[answer(6, 6)]), ["a call has no answer"]);
        assert_eq!(
            problems(&calls, &[answer(6, 6), answer(6, 6), answer(7, 6)]),
            [
                "an answer to no open call",
                "a result is not the parameters of its call"
            ]
        );
        let failed = json!({ "jsonrpc": "2.0", "id": 7, "error": { "code": -32603, "message": "x" } });
        assert_eq!(
            problems(&calls, &[answer(6, 6), failed]),
            ["a call failed with code -32603"]
        );
    }
}
