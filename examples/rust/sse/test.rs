use crate::support::{Server, TestResult};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};

#[test]
fn events_arrive_in_order() -> TestResult {
    let server = Server::start(env!("CARGO_BIN_EXE_sse"), &[])?;
    let response = server.open("/ticks", &[])?;

    assert_eq!(response.status().as_u16(), 200);
    let content_type = response.headers().get("content-type").ok_or("no content type")?;
    assert!(content_type.to_str()?.starts_with("text/event-stream"));

    let mut lines = BufReader::new(response.into_body().into_reader()).lines();
    for count in 1..=3 {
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
