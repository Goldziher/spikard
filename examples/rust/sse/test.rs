use crate::support::{Server, TestResult};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::ops::RangeInclusive;

/// Open a stream and compare its first events with `counts`.
fn check_ticks(server: &Server, headers: &[(&str, &str)], counts: RangeInclusive<u64>) -> TestResult {
    let response = server.open("/ticks", headers)?;

    assert_eq!(response.status().as_u16(), 200);
    let content_type = response.headers().get("content-type").ok_or("no content type")?;
    assert!(content_type.to_str()?.starts_with("text/event-stream"));

    let mut lines = BufReader::new(response.into_body().into_reader()).lines();
    for count in counts {
        let mut event = BTreeSet::new();
        loop {
            let line = lines.next().ok_or("the stream ended early")??;
            if line.is_empty() {
                break;
            }
            event.insert(line);
        }
        let expected = [
            "event: tick".to_string(),
            format!("id: {count}"),
            format!("data: {{\"count\":{count}}}"),
        ];
        assert_eq!(event, BTreeSet::from(expected));
    }
    Ok(())
}

#[test]
fn every_client_gets_all_events_in_order() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_sse"), &[])?;

    check_ticks(&server, &[], 1..=3)?;
    check_ticks(&server, &[], 1..=3)
}

#[test]
fn a_client_that_connects_again_continues_after_its_last_event() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_sse"), &[])?;

    check_ticks(&server, &[("last-event-id", "7")], 8..=9)
}
