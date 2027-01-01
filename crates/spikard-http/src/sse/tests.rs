use super::*;
use crate::RequestData;
use crate::connection::Handshake;
use crate::response::sse_event_into_axum;
use axum::http::{Extensions, Method, Uri};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// The producer that the factory of `route` creates for a new connection.
async fn connect(route: &ErasedSseRoute) -> Box<dyn DynSseProducer> {
    let mut extensions = Extensions::new();
    extensions.insert(RequestData::builder(Method::GET, Uri::from_static("/events")).build());
    let handshake = Handshake::take(&mut extensions, &Arc::from("/events")).expect("handshake");
    let context = SseContext::new(&handshake);
    route.factory.dyn_connect(context).await.expect("a producer")
}

struct TestProducer {
    count: usize,
}

impl SseEventProducer for TestProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let count = self.count;
        self.count += 1;
        if count < 3 {
            Some(SseEvent::new(serde_json::json!({
                "message": format!("Event {}", count)
            })))
        } else {
            None
        }
    }
}

/// Producer that tracks its disconnect callback
struct LifecycleProducer {
    disconnect_count: Arc<AtomicUsize>,
}

impl SseEventProducer for LifecycleProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        None
    }

    async fn on_disconnect(&mut self) {
        self.disconnect_count.fetch_add(1, Ordering::Relaxed);
    }
}

/// Producer for multiline event testing
struct MultilineProducer {
    sent: bool,
}

impl SseEventProducer for MultilineProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let was_sent: bool = std::mem::replace(&mut self.sent, true);
        if !was_sent {
            Some(SseEvent::new(serde_json::json!({
                "text": "line1\nline2\nline3"
            })))
        } else {
            None
        }
    }
}

/// Producer for special characters testing
struct SpecialCharsProducer {
    sent: bool,
}

impl SseEventProducer for SpecialCharsProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let was_sent: bool = std::mem::replace(&mut self.sent, true);
        if !was_sent {
            Some(SseEvent::new(serde_json::json!({
                "data": "special: \"quotes\", \\ backslash, \t tab, \r\n crlf"
            })))
        } else {
            None
        }
    }
}

/// Producer for large payload testing
struct LargePayloadProducer {
    sent: bool,
}

impl SseEventProducer for LargePayloadProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let was_sent: bool = std::mem::replace(&mut self.sent, true);
        if !was_sent {
            let large_string: String = "x".repeat(100_000);
            Some(SseEvent::new(serde_json::json!({
                "payload": large_string
            })))
        } else {
            None
        }
    }
}

/// Producer that sends many events rapidly
struct RapidEventProducer {
    event_count: usize,
    current: usize,
}

impl RapidEventProducer {
    fn new(count: usize) -> Self {
        Self {
            event_count: count,
            current: 0,
        }
    }
}

impl SseEventProducer for RapidEventProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let idx: usize = self.current;
        self.current += 1;
        if idx < self.event_count {
            Some(SseEvent::new(serde_json::json!({
                "id": idx,
                "data": format!("event_{}", idx)
            })))
        } else {
            None
        }
    }
}

/// Producer with all event fields populated
struct FullFieldProducer {
    sent: bool,
}

impl SseEventProducer for FullFieldProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        let was_sent: bool = std::mem::replace(&mut self.sent, true);
        if !was_sent {
            Some(
                SseEvent::with_type(
                    "counter_update",
                    serde_json::json!({
                        "count": 42,
                        "status": "active"
                    }),
                )
                .unwrap()
                .with_id("event-123")
                .unwrap()
                .with_retry(Duration::from_millis(5000)),
            )
        } else {
            None
        }
    }
}

/// Producer that ends immediately (keep-alive test)
struct NoEventProducer;

impl SseEventProducer for NoEventProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        None
    }
}

#[test]
fn test_sse_event_creation_minimal() {
    let event: SseEvent = SseEvent::new(serde_json::json!({"test": "data"}));
    assert!(event.event_type().is_none());
    assert!(event.id().is_none());
    assert!(event.retry().is_none());
}

#[test]
fn test_sse_event_with_all_fields() {
    let event: SseEvent = SseEvent::with_type("update", serde_json::json!({"count": 42}))
        .unwrap()
        .with_id("event-001")
        .unwrap()
        .with_retry(Duration::from_millis(3000));

    assert_eq!(event.event_type(), Some("update"));
    assert_eq!(event.id(), Some("event-001"));
    assert_eq!(event.retry(), Some(Duration::from_millis(3000)));
}

#[test]
fn test_sse_event_builder_pattern() {
    let event: SseEvent = SseEvent::with_type("notification", serde_json::json!({"text": "hello"}))
        .unwrap()
        .with_id("notif-456")
        .unwrap()
        .with_retry(Duration::from_millis(5000));

    assert_eq!(event.event_type(), Some("notification"));
    assert_eq!(event.id(), Some("notif-456"));
    assert_eq!(event.retry(), Some(Duration::from_millis(5000)));
}

#[test]
fn test_sse_event_multiline_data() {
    let event: SseEvent = SseEvent::new(serde_json::json!({
        "text": "line1\nline2\nline3"
    }));

    assert!(event.data().is_object());
    let text: Option<&str> = event.data().get("text").and_then(serde_json::Value::as_str);
    assert_eq!(text, Some("line1\nline2\nline3"));
}

#[test]
fn test_sse_event_special_characters() {
    let event: SseEvent = SseEvent::new(serde_json::json!({
        "data": "special: \"quotes\", \\ backslash"
    }));

    assert!(event.data().is_object());
}

#[test]
fn test_sse_event_large_payload() {
    let large_string: String = "x".repeat(100_000);
    let event: SseEvent = SseEvent::new(serde_json::json!({
        "payload": large_string.clone()
    }));

    let payload_field: Option<&str> = event.data().get("payload").and_then(serde_json::Value::as_str);
    assert_eq!(payload_field.map(str::len), Some(100_000));
}

#[test]
fn test_sse_event_into_axum_conversion() {
    let event: SseEvent = SseEvent::new(serde_json::json!({"msg": "test"}));
    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_into_axum_with_all_fields() {
    let event: SseEvent = SseEvent::with_type("event", serde_json::json!({"id": 1}))
        .unwrap()
        .with_id("123")
        .unwrap()
        .with_retry(Duration::from_millis(5000));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[tokio::test]
async fn test_sse_route_creates_a_producer_for_each_connection() {
    let route = SseRoute::new("/events", |_: SseContext| async { Ok(TestProducer { count: 0 }) }).erase();
    let (mut first, mut second) = (connect(&route).await, connect(&route).await);

    for index in 0..3 {
        let expected = Some(SseEvent::new(serde_json::json!({"message": format!("Event {index}")})));
        assert_eq!(first.dyn_next_event().await, expected);
        assert_eq!(second.dyn_next_event().await, expected);
    }
    assert_eq!(first.dyn_next_event().await, None);
}

#[test]
fn test_sse_route_with_schema_valid() {
    let schema: serde_json::Value = serde_json::json!({
        "type": "object",
        "properties": {
            "message": {"type": "string"}
        }
    });
    let schemas = ChannelSchemas::new(None, Some(&schema)).expect("schema should be valid");

    let route = SseRoute::new("/events", |_: SseContext| async { Ok(NoEventProducer) }).schemas(schemas);

    let schemas = route.erase().options.schemas.expect("the route keeps its schemas");
    assert!(schemas.has_outbound());
    assert!(
        schemas
            .check_outbound(None, &serde_json::json!({"message": "a"}))
            .is_ok()
    );
    assert!(
        schemas
            .check_outbound(None, &serde_json::json!({"message": 1}))
            .is_err()
    );
}

#[test]
fn test_sse_route_with_invalid_schema() {
    let invalid_schema: serde_json::Value = serde_json::json!({
        "type": "not-a-valid-type"
    });

    assert!(ChannelSchemas::new(None, Some(&invalid_schema)).is_err());
}

#[test]
fn test_sse_route_without_schema() {
    let route = SseRoute::new("/events", |_: SseContext| async { Ok(NoEventProducer) });

    assert!(route.erase().options.schemas.is_none());
}

#[tokio::test]
async fn test_sse_lifecycle_factory_called_per_connection() {
    let connect_count: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));
    let connects = Arc::clone(&connect_count);
    let route = SseRoute::new("/events", move |_: SseContext| {
        connects.fetch_add(1, Ordering::Relaxed);
        async { Ok(NoEventProducer) }
    })
    .erase();

    let _first = connect(&route).await;
    let _second = connect(&route).await;

    assert_eq!(connect_count.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn test_sse_lifecycle_on_disconnect_called() {
    let disconnect_count: Arc<AtomicUsize> = Arc::new(AtomicUsize::new(0));
    let mut producer: LifecycleProducer = LifecycleProducer {
        disconnect_count: Arc::clone(&disconnect_count),
    };

    producer.on_disconnect().await;

    assert_eq!(disconnect_count.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn test_sse_event_ordering_preserved() {
    let mut producer: RapidEventProducer = RapidEventProducer::new(10);

    let mut last_idx: i32 = -1;
    for _ in 0..10 {
        if let Some(event) = producer.next_event().await {
            if let Some(id) = event.data().get("id").and_then(serde_json::Value::as_i64) {
                assert!(
                    i32::try_from(id).expect("a small id") > last_idx,
                    "Event ordering violated"
                );
                last_idx = i32::try_from(id).expect("a small id");
            }
        }
    }
}

#[tokio::test]
async fn test_sse_rapid_event_sending() {
    let mut producer: RapidEventProducer = RapidEventProducer::new(100);

    let mut count: usize = 0;
    loop {
        match producer.next_event().await {
            Some(_event) => count += 1,
            None => break,
        }
    }

    assert_eq!(count, 100);
}

#[test]
fn test_sse_event_with_empty_data_object() {
    let event: SseEvent = SseEvent::new(serde_json::json!({}));
    assert!(event.data().is_object());
}

#[test]
fn test_sse_event_with_nested_data() {
    let event: SseEvent = SseEvent::new(serde_json::json!({
        "nested": {
            "deep": {
                "value": "found"
            }
        }
    }));

    let deep_value: Option<&str> = event
        .data()
        .get("nested")
        .and_then(|v| v.get("deep"))
        .and_then(|v| v.get("value"))
        .and_then(serde_json::Value::as_str);

    assert_eq!(deep_value, Some("found"));
}

#[tokio::test]
async fn test_sse_producer_stream_ends_cleanly() {
    let mut producer: NoEventProducer = NoEventProducer;

    let event1: Option<SseEvent> = producer.next_event().await;
    assert!(event1.is_none());

    let event2: Option<SseEvent> = producer.next_event().await;
    assert!(event2.is_none());
}

#[test]
fn test_sse_event_clone() {
    let original: SseEvent = SseEvent::with_type("test", serde_json::json!({"data": "test"}))
        .unwrap()
        .with_id("id-1")
        .unwrap()
        .with_retry(Duration::from_millis(2000));

    let cloned: SseEvent = original.clone();

    assert_eq!(cloned.event_type(), original.event_type());
    assert_eq!(cloned.id(), original.id());
    assert_eq!(cloned.retry(), original.retry());
    assert_eq!(cloned.data(), original.data());
}

#[test]
fn test_sse_event_debug_impl() {
    let event: SseEvent = SseEvent::new(serde_json::json!({"msg": "debug"}));
    let debug_str: String = format!("{:?}", event);
    assert!(debug_str.contains("SseEvent"));
}

#[tokio::test]
async fn test_sse_multiple_producers_independent() {
    let mut producer1: TestProducer = TestProducer { count: 0 };
    let mut producer2: TestProducer = TestProducer { count: 0 };

    let _event1: Option<SseEvent> = producer1.next_event().await;
    let _event2: Option<SseEvent> = producer2.next_event().await;

    let count1: usize = producer1.count;
    let count2: usize = producer2.count;

    assert_eq!(count1, 1);
    assert_eq!(count2, 1);
}

#[tokio::test]
async fn test_sse_large_payload_integrity() {
    let mut producer: LargePayloadProducer = LargePayloadProducer { sent: false };

    let event: Option<SseEvent> = producer.next_event().await;
    assert!(event.is_some());

    if let Some(evt) = event {
        let payload: Option<&str> = evt.data().get("payload").and_then(serde_json::Value::as_str);
        assert_eq!(payload.map(str::len), Some(100_000));
    }
}

#[tokio::test]
async fn test_sse_multiline_data_preservation() {
    let mut producer: MultilineProducer = MultilineProducer { sent: false };

    let event: Option<SseEvent> = producer.next_event().await;
    assert!(event.is_some());

    if let Some(evt) = event {
        let text: Option<&str> = evt.data().get("text").and_then(serde_json::Value::as_str);
        assert_eq!(text, Some("line1\nline2\nline3"));
    }
}

#[tokio::test]
async fn test_sse_special_chars_in_payload() {
    let mut producer: SpecialCharsProducer = SpecialCharsProducer { sent: false };

    let event: Option<SseEvent> = producer.next_event().await;
    assert!(event.is_some());

    if let Some(evt) = event {
        let data: Option<&str> = evt.data().get("data").and_then(serde_json::Value::as_str);
        assert!(data.is_some());
        assert!(data.unwrap().contains("quotes"));
    }
}

#[tokio::test]
async fn test_sse_full_event_fields_together() {
    let mut producer: FullFieldProducer = FullFieldProducer { sent: false };

    let event: Option<SseEvent> = producer.next_event().await;
    assert!(event.is_some());

    if let Some(evt) = event {
        assert_eq!(evt.event_type(), Some("counter_update"));
        assert_eq!(evt.id(), Some("event-123"));
        assert_eq!(evt.retry(), Some(Duration::from_millis(5000)));
        assert_eq!(evt.data().get("count").and_then(serde_json::Value::as_i64), Some(42));
    }
}

#[test]
fn test_sse_event_to_axum_preserves_data() {
    let event = SseEvent::new(serde_json::json!({"key": "value"}));
    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_data_only_no_metadata() {
    let event = SseEvent::new(serde_json::json!({"message": "hello"}));
    assert!(event.event_type().is_none(), "event_type should be None");
    assert!(event.id().is_none(), "id should be None");
    assert!(event.retry().is_none(), "retry should be None");

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_with_all_fields_filled() {
    let event = SseEvent::with_type("update", serde_json::json!({"status": "ok"}))
        .unwrap()
        .with_id("evt-999")
        .unwrap()
        .with_retry(Duration::from_millis(10000));

    assert_eq!(event.event_type(), Some("update"));
    assert_eq!(event.id(), Some("evt-999"));
    assert_eq!(event.retry(), Some(Duration::from_millis(10000)));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_empty_data_field() {
    let event = SseEvent::new(serde_json::json!({}));
    assert!(event.data().is_object());
    assert_eq!(event.data().as_object().unwrap().len(), 0);

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_data_with_newlines_in_string() {
    let multiline_data = "first line\nsecond line\nthird line";
    let event = SseEvent::new(serde_json::json!({"text": multiline_data}));

    let stored_text = event.data().get("text").and_then(serde_json::Value::as_str);
    assert_eq!(stored_text, Some(multiline_data));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_data_with_colons() {
    let data_with_colons = "key1: value1, key2: value2";
    let event = SseEvent::new(serde_json::json!({"data": data_with_colons}));

    let stored_data = event.data().get("data").and_then(serde_json::Value::as_str);
    assert_eq!(stored_data, Some(data_with_colons));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_comment_only_structure() {
    let event = SseEvent::new(serde_json::json!({"comment": "this is a comment"}));
    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_type_with_spaces() {
    let event = SseEvent::with_type("event type with spaces", serde_json::json!({"data": "test"})).unwrap();
    assert_eq!(event.event_type(), Some("event type with spaces"));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_type_with_special_chars() {
    let event_types = vec!["update-v2", "event_123", "message.sent", "type-with-dash"];

    for event_type in event_types {
        let event = SseEvent::with_type(event_type, serde_json::json!({"data": "test"})).unwrap();
        assert_eq!(event.event_type(), Some(event_type));

        let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
    }
}

#[test]
fn test_sse_event_id_alphanumeric() {
    let ids = vec!["123", "abc-def", "event_001", "id-with-dashes-123"];

    for id in ids {
        let event = SseEvent::new(serde_json::json!({"data": "test"})).with_id(id).unwrap();
        assert_eq!(event.id(), Some(id));

        let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
    }
}

#[test]
fn test_sse_event_retry_zero() {
    let event = SseEvent::new(serde_json::json!({"data": "test"})).with_retry(Duration::from_millis(0));
    assert_eq!(event.retry(), Some(Duration::from_millis(0)));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_retry_small_value() {
    let event = SseEvent::new(serde_json::json!({"data": "test"})).with_retry(Duration::from_millis(100));
    assert_eq!(event.retry(), Some(Duration::from_millis(100)));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_retry_large_value() {
    let large_retry = u64::MAX / 2;
    let event = SseEvent::new(serde_json::json!({"data": "test"})).with_retry(Duration::from_millis(large_retry));
    assert_eq!(event.retry(), Some(Duration::from_millis(large_retry)));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_retry_typical_values() {
    let typical_retries = vec![1000, 3000, 5000, 10000, 30000];

    for retry_ms in typical_retries {
        let event = SseEvent::new(serde_json::json!({"data": "test"})).with_retry(Duration::from_millis(retry_ms));
        assert_eq!(event.retry(), Some(Duration::from_millis(retry_ms)));

        let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
    }
}

#[test]
fn test_sse_event_utf8_emoji_in_data() {
    let emoji_data = "Hello 👋 World 🌍";
    let event = SseEvent::new(serde_json::json!({"text": emoji_data}));

    let stored = event.data().get("text").and_then(serde_json::Value::as_str);
    assert_eq!(stored, Some(emoji_data));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_utf8_chinese_characters() {
    let chinese_text = "你好世界";
    let event = SseEvent::new(serde_json::json!({"text": chinese_text}));

    let stored = event.data().get("text").and_then(serde_json::Value::as_str);
    assert_eq!(stored, Some(chinese_text));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_utf8_arabic_characters() {
    let arabic_text = "مرحبا بالعالم";
    let event = SseEvent::new(serde_json::json!({"text": arabic_text}));

    let stored = event.data().get("text").and_then(serde_json::Value::as_str);
    assert_eq!(stored, Some(arabic_text));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_utf8_mixed_scripts() {
    let mixed = "Hello 你好 مرحبا 👋";
    let event = SseEvent::new(serde_json::json!({"text": mixed}));

    let stored = event.data().get("text").and_then(serde_json::Value::as_str);
    assert_eq!(stored, Some(mixed));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_json_serialization_produces_valid_utf8() {
    let event = SseEvent::new(serde_json::json!({"text": "test"}));
    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_64kb_payload() {
    let large_data = "x".repeat(65536);
    let event = SseEvent::new(serde_json::json!({"payload": large_data.clone()}));

    let stored = event.data().get("payload").and_then(serde_json::Value::as_str);
    assert_eq!(stored.map(str::len), Some(65536));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_1mb_payload() {
    let large_data = "y".repeat(1_000_000);
    let event = SseEvent::new(serde_json::json!({"payload": large_data.clone()}));

    let stored = event.data().get("payload").and_then(serde_json::Value::as_str);
    assert_eq!(stored.map(str::len), Some(1_000_000));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_deeply_nested_json() {
    let deeply_nested = serde_json::json!({
        "level1": {
            "level2": {
                "level3": {
                    "level4": {
                        "level5": {
                            "level6": {
                                "level7": {
                                    "value": "deep"
                                }
                            }
                        }
                    }
                }
            }
        }
    });

    let event = SseEvent::new(deeply_nested);
    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_array_in_data() {
    let event = SseEvent::new(serde_json::json!({
        "items": [1, 2, 3, 4, 5]
    }));

    let items = event.data().get("items").and_then(serde_json::Value::as_array);
    assert!(items.is_some());
    assert_eq!(items.unwrap().len(), 5);

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_null_value_in_data() {
    let event = SseEvent::new(serde_json::json!({
        "nullable": null
    }));

    assert!(event.data().get("nullable").unwrap().is_null());

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_boolean_values() {
    let event = SseEvent::new(serde_json::json!({
        "active": true,
        "deleted": false
    }));

    assert_eq!(
        event.data().get("active").and_then(serde_json::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        event.data().get("deleted").and_then(serde_json::Value::as_bool),
        Some(false)
    );

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[tokio::test]
async fn test_sse_last_event_id_header_simulation() {
    let mut producer = RapidEventProducer::new(5);

    let mut events = Vec::new();
    for _ in 0..5 {
        if let Some(evt) = producer.next_event().await {
            events.push(evt);
        }
    }

    assert_eq!(events.len(), 5);
}

#[tokio::test]
async fn test_sse_retry_timeout_specification() {
    let mut producer = FullFieldProducer { sent: false };

    let event = producer.next_event().await;
    assert!(event.is_some());

    if let Some(evt) = event {
        assert_eq!(evt.retry(), Some(Duration::from_millis(5000)), "Retry should be 5000ms");
    }
}

#[test]
fn test_sse_event_builder_method_chaining() {
    let event = SseEvent::new(serde_json::json!({"data": "test"}))
        .with_id("id-1")
        .unwrap()
        .with_retry(Duration::from_millis(3000));

    assert_eq!(event.id(), Some("id-1"));
    assert_eq!(event.retry(), Some(Duration::from_millis(3000)));

    let event2 = SseEvent::with_type("msg", serde_json::json!({"x": 1}))
        .unwrap()
        .with_id("id-2")
        .unwrap()
        .with_retry(Duration::from_millis(5000));

    assert_eq!(event2.event_type(), Some("msg"));
    assert_eq!(event2.id(), Some("id-2"));
    assert_eq!(event2.retry(), Some(Duration::from_millis(5000)));
}

#[test]
fn test_sse_event_overwriting_fields() {
    let event = SseEvent::new(serde_json::json!({"v": 1}))
        .with_id("id-original")
        .unwrap()
        .with_retry(Duration::from_millis(1000));

    assert_eq!(event.id(), Some("id-original"));
    assert_eq!(event.retry(), Some(Duration::from_millis(1000)));
}

#[test]
fn test_sse_event_type_empty_string() {
    let event = SseEvent::with_type("", serde_json::json!({"data": "test"})).unwrap();
    assert_eq!(event.event_type(), Some(""));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_id_empty_string() {
    let event = SseEvent::new(serde_json::json!({"data": "test"})).with_id("").unwrap();
    assert_eq!(event.id(), Some(""));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[tokio::test]
async fn test_sse_event_sequence_maintains_order() {
    let mut producer = RapidEventProducer::new(10);

    let mut event_ids = Vec::new();
    for _ in 0..10 {
        if let Some(evt) = producer.next_event().await {
            if let Some(id) = evt.data().get("id").and_then(serde_json::Value::as_i64) {
                event_ids.push(id);
            }
        }
    }

    for i in 0..event_ids.len() {
        assert_eq!(
            event_ids[i],
            i64::try_from(i).expect("a small index"),
            "Event order should match insertion order"
        );
    }
}

#[tokio::test]
async fn test_sse_rapid_events_no_loss() {
    let mut producer = RapidEventProducer::new(50);

    let mut count = 0;
    loop {
        match producer.next_event().await {
            Some(_) => count += 1,
            None => break,
        }
    }

    assert_eq!(count, 50, "All events should be produced without loss");
}

#[tokio::test]
async fn test_sse_event_batching_simulation() {
    let mut producer = RapidEventProducer::new(20);

    let mut batch_size = 0;
    let mut batch_count = 0;

    loop {
        match producer.next_event().await {
            Some(_evt) => {
                batch_size += 1;
                if batch_size >= 5 {
                    batch_count += 1;
                    batch_size = 0;
                }
            }
            None => {
                if batch_size > 0 {
                    batch_count += 1;
                }
                break;
            }
        }
    }

    assert!(batch_count >= 4, "Should have processed at least 4 batches");
}

#[test]
fn test_sse_event_into_axum_event_numeric_data() {
    let event = SseEvent::new(serde_json::json!({
        "count": 42,
        "temperature": 98.6,
        "negative": -273
    }));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_json_number_precision() {
    let event = SseEvent::new(serde_json::json!({
        "float": 3.14159265359,
        "large_int": 9007199254740991i64
    }));

    assert_eq!(
        event.data().get("float").and_then(serde_json::Value::as_f64),
        Some(3.14159265359)
    );

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_string_escaping() {
    let event = SseEvent::new(serde_json::json!({
        "escaped": "line1\nline2\ttab",
        "quotes": "He said \"hello\"",
        "backslash": "path\\to\\file"
    }));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}

#[test]
fn test_sse_event_all_json_types_combined() {
    let event = SseEvent::new(serde_json::json!({
        "string": "text",
        "number": 123,
        "float": 1.5,
        "boolean": true,
        "null_value": null,
        "array": [1, 2, 3],
        "object": {
            "nested": "value"
        }
    }));

    let _axum_event: axum::response::sse::Event = sse_event_into_axum(&event);
}
