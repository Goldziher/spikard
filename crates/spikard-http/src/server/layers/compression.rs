//! Step 9: compressed request bodies and compressed responses.
//!
//! The settings of a compression layer are fixed, so `stack.rs` applies this step to each endpoint and not to the
//! router.

use super::{Step, StepProbe};
use crate::CompressionConfig;
use crate::error::{ConfigError, Error, FailureInfo};
use crate::telemetry::metrics::mark_known_length;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{ACCEPT_ENCODING, CONTENT_ENCODING};
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, Version};
use axum::middleware::Next;
use axum::response::Response;
use http_body_util::Limited;
use spikard_core::ProblemCode;
use std::convert::Infallible;
use tower::util::MapResponseLayer;
use tower::{ServiceExt, service_fn};
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{And, NotForContentType, Predicate, SizeAbove};
use tower_http::decompression::{DecompressionBody, RequestDecompression};

const MAX_GZIP_QUALITY: u32 = 9;
const MAX_BROTLI_QUALITY: u32 = 11;

/// Compresses a response from the minimum size on, but no gRPC message, image, event stream or failure.
pub(crate) type CompressionPredicate = And<
    And<And<And<SizeAbove, NotForContentType>, NotForContentType>, NotForContentType>,
    fn(StatusCode, Version, &HeaderMap, &Extensions) -> bool,
>;

/// Compresses a response, after a function that marks one with a known length.
pub(crate) type ResponseLayer = (
    CompressionLayer<CompressionPredicate>,
    MapResponseLayer<fn(Response) -> Response>,
);

/// What [`decompress`] needs to know about its endpoint.
#[derive(Debug, Clone)]
pub(crate) struct DecompressionState {
    /// Largest body after decompression, from `RoutePolicy::body_limit`
    pub(crate) limit: Option<usize>,
    pub(crate) probe: StepProbe,
}

/// The coding of a request body, as `Content-Encoding` names it.
#[derive(Debug, PartialEq, Eq)]
enum Coding {
    /// No coding, or only `identity`
    Identity,
    /// One coding that the server can undo, by its canonical name
    Compressed(&'static str),
    /// Another coding, or more than one
    Unsupported,
}

impl Coding {
    fn of(headers: &HeaderMap) -> Self {
        let mut found = Self::Identity;
        for value in headers.get_all(CONTENT_ENCODING) {
            let Ok(value) = value.to_str() else {
                return Self::Unsupported;
            };
            for coding in value.split(',').map(str::trim) {
                let name = match coding.to_ascii_lowercase().as_str() {
                    "" | "identity" => continue,
                    "gzip" | "x-gzip" => "gzip",
                    "br" => "br",
                    _ => return Self::Unsupported,
                };
                if found != Self::Identity {
                    return Self::Unsupported;
                }
                found = Self::Compressed(name);
            }
        }
        found
    }
}

/// Decompress a gzip or brotli request body.
///
/// Records [`Step::Compression`](super::Step::Compression). It limits the decompressed bytes, so that a small body
/// cannot expand without bound, and removes `Content-Encoding` and `Content-Length`. Any other encoding gets 415.
///
/// Whoever reads the body gets the error of `http_body_util::Limited`, as for a body without a coding.
pub(crate) async fn decompress(State(state): State<DecompressionState>, mut request: Request, next: Next) -> Response {
    state.probe.record(Step::Compression);

    let coding = match Coding::of(request.headers()) {
        Coding::Compressed(coding) => coding,
        Coding::Identity => {
            request.headers_mut().remove(CONTENT_ENCODING);
            return next.run(request).await;
        }
        Coding::Unsupported => return unsupported_coding(),
    };
    // ~keep `RequestDecompression` reads the first header only and compares it with the exact name.
    request
        .headers_mut()
        .insert(CONTENT_ENCODING, HeaderValue::from_static(coding));

    let limit = state.limit;
    let decompression = RequestDecompression::new(service_fn(move |request: Request<DecompressionBody<Body>>| {
        let next = next.clone();
        async move { Ok::<_, Infallible>(next.run(request.map(|body| limited(body, limit))).await) }
    }));
    match decompression.oneshot(request).await {
        Ok(response) => response.map(Body::new),
        Err(never) => match never {},
    }
}

fn limited(body: DecompressionBody<Body>, limit: Option<usize>) -> Body {
    match limit {
        Some(limit) => Body::new(Limited::new(body, limit)),
        None => Body::new(body),
    }
}

fn unsupported_coding() -> Response {
    let error = Error::Rejected {
        code: ProblemCode::UnsupportedMediaType,
        detail: Some("The content coding of the request body is not supported; use gzip or br".to_string()),
        retry_after: None,
    };
    let mut response = error.into_axum();
    response
        .headers_mut()
        .insert(ACCEPT_ENCODING, HeaderValue::from_static("gzip, br"));
    response
}

/// Check a compression setting. `field` is its path, for example `compression`.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidValue`] for a quality that no enabled encoding has.
pub(crate) fn check(field: &str, config: &CompressionConfig) -> Result<(), ConfigError> {
    let (maximum, encoding) = if config.gzip && !config.brotli {
        (MAX_GZIP_QUALITY, "gzip")
    } else {
        (MAX_BROTLI_QUALITY, "brotli")
    };
    if config.quality > maximum {
        return Err(ConfigError::InvalidValue {
            field: format!("{field}.quality"),
            reason: format!("must be at most {maximum}, the highest quality of {encoding}"),
        });
    }
    Ok(())
}

/// The layer that compresses the responses of an endpoint with `RoutePolicy::compression`.
///
/// A configuration with both encodings off compresses nothing, so a route can turn off the setting of the server.
/// Gzip uses its highest quality for one that only brotli has.
///
/// The metrics count a body without a known length as an open stream, so the inner layer marks a response that has a
/// length before the compression removes it.
pub(crate) fn response_layer(config: &CompressionConfig) -> ResponseLayer {
    let min_size = u64::try_from(config.min_size).unwrap_or(u64::MAX);
    let predicate = SizeAbove::new(min_size)
        .and(NotForContentType::GRPC)
        .and(NotForContentType::IMAGES)
        .and(NotForContentType::SSE)
        .and(is_not_a_failure as fn(StatusCode, Version, &HeaderMap, &Extensions) -> bool);
    let quality = i32::try_from(config.quality).unwrap_or(i32::MAX);
    let compression = CompressionLayer::new()
        .gzip(config.gzip)
        .br(config.brotli)
        // ~keep Each encoder cuts the value to its own maximum.
        .quality(CompressionLevel::Precise(quality))
        .compress_when(predicate);
    // ~keep The second layer of a pair is the inner one.
    (
        compression,
        MapResponseLayer::new(mark_known_length as fn(Response) -> Response),
    )
}

/// The `on_error` hooks run outside this step and can replace the body, so they have to receive it uncompressed.
fn is_not_a_failure(status: StatusCode, _version: Version, _headers: &HeaderMap, extensions: &Extensions) -> bool {
    !status.is_server_error() && extensions.get::<FailureInfo>().is_none()
}

#[cfg(test)]
mod tests {
    use super::super::shield::test_support;
    use super::*;
    use crate::{Route, ServerConfig};
    use axum::Router;
    use axum::body::to_bytes;
    use axum::http::Request as HttpRequest;
    use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
    use axum::middleware::from_fn_with_state;
    use axum::response::IntoResponse;
    use axum::routing::{get, post};
    use http_body_util::LengthLimitError;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    const TEXT: &str = "the quick brown fox jumps over the lazy dog";

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(data).expect("compress");
        encoder.finish().expect("compress")
    }

    fn brotli(data: &[u8]) -> Vec<u8> {
        let mut compressed = Vec::new();
        brotli::CompressorWriter::new(&mut compressed, 4096, 5, 22)
            .write_all(data)
            .expect("compress");
        compressed
    }

    fn is_over_limit(error: &(dyn std::error::Error + 'static)) -> bool {
        error.is::<LengthLimitError>() || error.source().is_some_and(is_over_limit)
    }

    /// Reads the body as step 10 does: 200 with the text, 413 over the limit, and 400 for a body that is not valid.
    /// A length that is still there has to be the one of the body.
    async fn read(headers: HeaderMap, body: Body) -> (StatusCode, String) {
        assert!(!headers.contains_key(CONTENT_ENCODING), "{headers:?}");
        match to_bytes(body, usize::MAX).await {
            Ok(body) => {
                if let Some(length) = headers.get(CONTENT_LENGTH) {
                    assert_eq!(length, body.len().to_string().as_str());
                }
                (StatusCode::OK, String::from_utf8(body.to_vec()).expect("UTF-8"))
            }
            Err(error) if is_over_limit(&error) => (StatusCode::PAYLOAD_TOO_LARGE, String::new()),
            Err(_) => (StatusCode::BAD_REQUEST, String::new()),
        }
    }

    async fn send(limit: Option<usize>, codings: &[&str], body: Vec<u8>) -> Response {
        let steps = Arc::new(Mutex::new(Vec::new()));
        let state = DecompressionState {
            limit,
            probe: StepProbe::new(Arc::clone(&steps)),
        };
        let router = Router::new()
            .route("/", post(read))
            .layer(from_fn_with_state(state, decompress));
        let mut request = HttpRequest::post("/").header(CONTENT_LENGTH, body.len());
        for coding in codings {
            request = request.header(CONTENT_ENCODING, *coding);
        }

        let response = router
            .oneshot(request.body(Body::from(body)).expect("request"))
            .await
            .expect("response");

        assert_eq!(*steps.lock().expect("steps"), [Step::Compression]);
        response
    }

    async fn text(response: Response) -> String {
        let body = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        String::from_utf8(body.to_vec()).expect("UTF-8")
    }

    #[tokio::test]
    async fn gzip_and_brotli_bodies_are_decompressed() {
        let cases = [
            ("gzip", gzip(TEXT.as_bytes())),
            ("X-GZIP", gzip(TEXT.as_bytes())),
            ("identity, gzip", gzip(TEXT.as_bytes())),
            ("br", brotli(TEXT.as_bytes())),
            ("identity", TEXT.as_bytes().to_vec()),
        ];
        for (coding, body) in cases {
            let response = send(Some(TEXT.len()), &[coding], body).await;
            assert_eq!(response.status(), StatusCode::OK, "{coding}");
            assert_eq!(text(response).await, TEXT, "{coding}");
        }
    }

    #[tokio::test]
    async fn a_small_body_that_expands_over_the_limit_gets_413() {
        const LIMIT: usize = 64 * 1024;
        let zeros = vec![0; 16 * LIMIT];
        for (coding, bomb) in [("gzip", gzip(&zeros)), ("br", brotli(&zeros))] {
            assert!(bomb.len() < LIMIT, "{coding}: the compressed body is within the limit");

            let refused = send(Some(LIMIT), &[coding], bomb.clone()).await;
            assert_eq!(refused.status(), StatusCode::PAYLOAD_TOO_LARGE, "{coding}");

            let unlimited = send(None, &[coding], bomb).await;
            assert_eq!(unlimited.status(), StatusCode::OK, "{coding}");
        }
    }

    #[tokio::test]
    async fn a_body_that_is_not_gzip_is_an_error_and_not_a_413() {
        let response = send(Some(1024), &["gzip"], TEXT.as_bytes().to_vec()).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn other_and_repeated_codings_get_415() {
        let requests: [&[&str]; 5] = [
            &["deflate"],
            &["zstd"],
            &["gzip, br"],
            &["gzip", "br"],
            &["gzip", "gzip"],
        ];
        for codings in requests {
            let response = send(None, codings, gzip(TEXT.as_bytes())).await;

            assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE, "{codings:?}");
            assert_eq!(response.headers()[ACCEPT_ENCODING], "gzip, br");
            let problem: serde_json::Value = serde_json::from_str(&text(response).await).expect("a problem");
            assert_eq!(problem["code"], "unsupported_media_type");
        }
    }

    /// The coding of a response, for the policy that `route` has on a server that compresses.
    async fn response_coding(route: CompressionConfig, content_type: &'static str) -> Option<String> {
        let config = ServerConfig {
            compression: Some(CompressionConfig::default()),
            ..ServerConfig::default()
        };
        let route = Route {
            compression: Some(route),
            ..Route::default()
        };
        let policy = test_support::policy(&config, &route);
        let layer = response_layer(policy.compression.as_deref().expect("a compression setting"));
        let body = move || async move { ([(CONTENT_TYPE, content_type)], "x".repeat(2000)) };
        let router = Router::new().route("/", get(body)).layer(layer);
        let request = HttpRequest::get("/")
            .header(ACCEPT_ENCODING, "gzip, br")
            .body(Body::empty())
            .expect("request");

        let response = router.oneshot(request).await.expect("response");

        assert_eq!(response.status(), StatusCode::OK);
        let coding = response.headers().get(CONTENT_ENCODING);
        coding.map(|coding| coding.to_str().expect("ASCII").to_string())
    }

    #[tokio::test]
    async fn a_route_replaces_the_compression_of_the_server_or_turns_it_off() {
        let route = |gzip, brotli, min_size| CompressionConfig {
            gzip,
            brotli,
            min_size,
            ..CompressionConfig::default()
        };
        let cases = [
            (route(true, true, 0), "text/plain", Some("br")),
            (route(true, false, 0), "text/plain", Some("gzip")),
            (route(true, true, 2001), "text/plain", None),
            (route(false, false, 0), "text/plain", None),
            (route(true, true, 0), "text/event-stream", None),
        ];
        for (config, content_type, expected) in cases {
            let coding = response_coding(config.clone(), content_type).await;
            assert_eq!(coding.as_deref(), expected, "{config:?} {content_type}");
        }
    }

    #[test]
    fn a_quality_that_no_enabled_encoding_has_is_refused() {
        let config = |gzip, brotli, quality| CompressionConfig {
            gzip,
            brotli,
            quality,
            ..CompressionConfig::default()
        };

        for accepted in [
            CompressionConfig::default(),
            config(true, true, 0),
            config(true, true, 11),
            config(false, true, 11),
            config(true, false, 9),
        ] {
            assert!(check("compression", &accepted).is_ok(), "{accepted:?}");
        }
        for (refused, expected) in [
            (
                config(true, true, 12),
                "compression.quality: must be at most 11, the highest quality of brotli",
            ),
            (
                config(false, true, u32::MAX),
                "compression.quality: must be at most 11, the highest quality of brotli",
            ),
            (
                config(true, false, 10),
                "compression.quality: must be at most 9, the highest quality of gzip",
            ),
        ] {
            let error = check("compression", &refused).expect_err(expected);
            assert_eq!(error.to_string(), expected);
        }
    }

    #[tokio::test]
    async fn a_failure_is_not_compressed() {
        let answers: [fn() -> Response; 2] = [
            || (StatusCode::BAD_GATEWAY, "x".repeat(2000)).into_response(),
            || {
                Error::BadRequest {
                    detail: "x".repeat(2000),
                }
                .into_axum()
            },
        ];
        for answer in answers {
            let router = Router::new()
                .route("/", get(move || async move { answer() }))
                .layer(response_layer(&CompressionConfig::default()));
            let request = HttpRequest::get("/")
                .header(ACCEPT_ENCODING, "gzip, br")
                .body(Body::empty())
                .expect("request");

            let response = router.oneshot(request).await.expect("response");

            assert!(
                !response.headers().contains_key(CONTENT_ENCODING),
                "{}",
                response.status()
            );
        }
    }
}
