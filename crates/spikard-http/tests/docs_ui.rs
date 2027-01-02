//! The Swagger UI and `ReDoc` pages load only pinned assets and escape what they interpolate.
//!
//! `scripts/docs_ui_assets.py check` compares the pinned hashes with the published files; the tests
//! here need no network, so they check only that each hash is present and well formed.

#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine;
use regex::Regex;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{OpenApiConfig, ServerConfig};
use tower::ServiceExt;

const SHA384_BYTES: usize = 48;
const HOSTILE: &str = r#"/x"><script>alert('1')</script>&amp;\"#;

fn openapi() -> OpenApiConfig {
    OpenApiConfig {
        enabled: true,
        ..Default::default()
    }
}

fn router(openapi: Option<OpenApiConfig>) -> Router {
    let config = ServerConfig {
        openapi,
        ..Default::default()
    };
    let router = build_router_with_handlers_and_config(Vec::new(), config, Vec::new()).expect("router");
    problems::checked(router)
}

async fn status(router: &Router, uri: &str) -> StatusCode {
    let request = Request::builder().uri(uri).body(Body::empty()).expect("request");
    router
        .clone()
        .oneshot(request)
        .await
        .expect("infallible service")
        .status()
}

async fn page(openapi: OpenApiConfig, uri: &str) -> String {
    let request = Request::builder().uri(uri).body(Body::empty()).expect("request");
    let response = router(Some(openapi))
        .oneshot(request)
        .await
        .expect("infallible service");
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    assert_eq!(response.headers()[header::CONTENT_TYPE], "text/html; charset=utf-8");
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    String::from_utf8(bytes.to_vec()).expect("UTF-8 page")
}

/// Every tag in the page, attributes included.
fn tags(html: &str) -> Vec<String> {
    let tag = Regex::new(r#"<[!/a-zA-Z](?:"[^"]*"|'[^']*'|[^"'>])*>"#).expect("regex");
    tag.find_iter(html).map(|found| found.as_str().to_string()).collect()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let attribute = Regex::new(&format!(r#"\s{name}="([^"]*)""#)).expect("regex");
    attribute.captures(tag).map(|captures| captures[1].to_string())
}

/// The tag names in the page, in order.
fn structure(html: &str) -> Vec<String> {
    tags(html)
        .iter()
        .map(|tag| {
            tag.trim_matches(['<', '>'])
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

fn unescape_html(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn assert_pinned(html: &str, expected_assets: usize) {
    let version = Regex::new(r"^https://[^/]+/[a-z-]+@\d+\.\d+\.\d+/").expect("regex");
    let mut assets = 0;
    for tag in tags(html) {
        let Some(url) = attribute(&tag, "src").or_else(|| attribute(&tag, "href")) else {
            continue;
        };
        assets += 1;
        assert!(version.is_match(&url), "no exact version in {tag}");
        assert_eq!(attribute(&tag, "crossorigin").as_deref(), Some("anonymous"), "{tag}");

        let integrity = attribute(&tag, "integrity").unwrap_or_else(|| panic!("no integrity in {tag}"));
        let hash = integrity.strip_prefix("sha384-").expect("SHA-384 integrity");
        let digest = base64::engine::general_purpose::STANDARD
            .decode(hash)
            .expect("base64 integrity");
        assert_eq!(digest.len(), SHA384_BYTES, "{tag}");
    }
    assert_eq!(assets, expected_assets, "{html}");
}

#[tokio::test]
async fn swagger_ui_assets_are_pinned() {
    assert_pinned(&page(openapi(), "/docs").await, 2);
}

#[tokio::test]
async fn redoc_assets_are_pinned() {
    assert_pinned(&page(openapi(), "/redoc").await, 1);
}

#[tokio::test]
async fn a_hostile_spec_path_adds_no_markup() {
    let hostile = OpenApiConfig {
        openapi_json_path: HOSTILE.to_string(),
        ..openapi()
    };
    for uri in ["/docs", "/redoc"] {
        let html = page(hostile.clone(), uri).await;
        assert!(!html.contains(r#""><script>"#), "{html}");
        assert_eq!(structure(&html), structure(&page(openapi(), uri).await), "{html}");
    }
}

#[tokio::test]
async fn a_hostile_title_adds_no_markup() {
    let hostile = OpenApiConfig {
        title: format!("</title>{HOSTILE}"),
        ..openapi()
    };
    for uri in ["/docs", "/redoc"] {
        let html = page(hostile.clone(), uri).await;
        assert!(!html.contains(r#""><script>"#), "{html}");
        assert_eq!(structure(&html), structure(&page(openapi(), uri).await), "{html}");

        let start = html.find("<title>").expect("title") + "<title>".len();
        let end = html.find("</title>").expect("end of title");
        assert!(unescape_html(&html[start..end]).starts_with(&hostile.title), "{html}");
    }
}

#[tokio::test]
async fn the_pages_load_the_configured_spec_path_unchanged() {
    for path in ["/openapi.json", HOSTILE, "/it's"] {
        let config = OpenApiConfig {
            openapi_json_path: path.to_string(),
            ..openapi()
        };

        let swagger = page(config.clone(), "/docs").await;
        let line = swagger
            .lines()
            .find_map(|line| line.trim().strip_prefix("url: "))
            .expect("url option");
        let literal = line.strip_suffix(',').expect("trailing comma");
        assert_eq!(serde_json::from_str::<String>(literal).expect("string literal"), path);

        let redoc = page(config, "/redoc").await;
        let element = tags(&redoc)
            .into_iter()
            .find(|tag| tag.starts_with("<redoc "))
            .expect("redoc element");
        let spec_url = attribute(&element, "spec-url").expect("spec-url");
        assert_eq!(unescape_html(&spec_url), path);
    }
}

#[tokio::test]
async fn the_pages_are_off_unless_enabled() {
    let disabled = OpenApiConfig::default();
    assert!(!disabled.enabled);
    for config in [None, Some(disabled)] {
        let router = router(config);
        for uri in ["/docs", "/redoc", "/openapi.json"] {
            assert_eq!(status(&router, uri).await, StatusCode::NOT_FOUND, "{uri}");
        }
    }
}
