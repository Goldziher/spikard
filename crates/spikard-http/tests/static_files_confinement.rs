//! Static files stay inside the configured directory: no dotfiles, and no symlinks that leave it.
//!
//! The generated Rust e2e suite serves `fixtures/static_files.json` with a plain `ServeDir`, so the
//! fixtures run against the framework here.

mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use common::{load_fixture, problems};
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{ServerConfig, StaticFilesConfig};
use std::path::Path;
use tempfile::TempDir;
use tower::ServiceExt;

const MARKER: &str = "file content";

fn config(directory: &Path) -> StaticFilesConfig {
    StaticFilesConfig {
        directory: directory.to_string_lossy().into_owned(),
        route_prefix: "/static".to_string(),
        ..Default::default()
    }
}

fn try_router(static_files: StaticFilesConfig) -> Result<Router, spikard_http::BuildError> {
    let config = ServerConfig {
        static_files: vec![static_files],
        ..Default::default()
    };
    build_router_with_handlers_and_config(Vec::new(), config, Vec::new())
}

fn router(static_files: StaticFilesConfig) -> Router {
    problems::checked(try_router(static_files).expect("router"))
}

async fn send(router: &Router, method: Method, uri: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .expect("request");
    let (parts, body) = router
        .clone()
        .oneshot(request)
        .await
        .expect("infallible service")
        .into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await.expect("body");
    let text = String::from_utf8(bytes.to_vec()).expect("UTF-8 body");
    (parts.status, parts.headers, text)
}

async fn assert_served(router: &Router, uri: &str) {
    let (status, _, body) = send(router, Method::GET, uri).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, MARKER), "{uri}");
}

/// The answer is the one for a file that does not exist, so it does not reveal that the file does.
async fn assert_hidden(router: &Router, uri: &str) {
    let missing = send(router, Method::GET, "/static/no-such-file.txt").await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);
    assert_eq!(send(router, Method::GET, uri).await, missing, "GET {uri}");

    let (status, _, _) = send(router, Method::HEAD, uri).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "HEAD {uri}");
}

#[tokio::test]
async fn a_directory_has_an_index_only_when_the_setting_is_on() {
    let directory = directory_with(&["index.html"]);
    let without_index = router(StaticFilesConfig {
        index_file: false,
        ..config(directory.path())
    });

    assert_served(&router(config(directory.path())), "/static/").await;
    assert_served(&without_index, "/static/index.html").await;
    assert_hidden(&without_index, "/static/").await;
}

fn directory_with(files: &[&str]) -> TempDir {
    let directory = tempfile::tempdir().expect("temp dir");
    for file in files {
        write_file(directory.path(), file, MARKER);
    }
    directory
}

fn write_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("file has a parent")).expect("create directory");
    std::fs::write(path, content).expect("write file");
}

#[tokio::test]
async fn dotfiles_are_not_served() {
    let directory = directory_with(&[
        "visible.txt",
        ".env",
        ".git/config",
        "nested/.secret/key.txt",
        ".site/index.html",
    ]);
    let router = router(config(directory.path()));

    assert_served(&router, "/static/visible.txt").await;
    for uri in [
        "/static/.env",
        "/static/%2eenv",
        "/static/%2Eenv",
        "/static/./.env",
        "/static//.env",
        "/static/.git/config",
        "/static/%2egit%2fconfig",
        "/static/.git",
        "/static/nested/.secret/key.txt",
        "/static/.site/",
    ] {
        assert_hidden(&router, uri).await;
    }
}

#[tokio::test]
async fn a_dot_inside_a_name_is_served() {
    let directory = directory_with(&["app.min.js", "v1.2/file.txt"]);
    let router = router(config(directory.path()));

    assert_served(&router, "/static/app.min.js").await;
    assert_served(&router, "/static/v1.2/file.txt").await;
}

#[tokio::test]
async fn a_dot_in_the_configured_directory_does_not_hide_its_files() {
    let parent = directory_with(&[".cache/site/file.txt"]);
    let router = router(config(&parent.path().join(".cache/site")));

    assert_served(&router, "/static/file.txt").await;
}

#[tokio::test]
async fn well_known_is_hidden_by_default() {
    let directory = directory_with(&[".well-known/security.txt"]);
    let router = router(config(directory.path()));

    assert_hidden(&router, "/static/.well-known/security.txt").await;
}

#[tokio::test]
async fn allowed_well_known_exempts_only_the_top_directory() {
    let directory = directory_with(&[
        ".well-known/security.txt",
        ".well-known/.env",
        ".well-known-backup/key.txt",
        "nested/.well-known/security.txt",
        ".env",
    ]);
    let router = router(StaticFilesConfig {
        allow_well_known: true,
        ..config(directory.path())
    });

    assert_served(&router, "/static/.well-known/security.txt").await;
    for uri in [
        "/static/.well-known/.env",
        "/static/.well-known-backup/key.txt",
        "/static/nested/.well-known/security.txt",
        "/static/.env",
    ] {
        assert_hidden(&router, uri).await;
    }
}

#[tokio::test]
async fn well_known_can_be_served_at_the_origin() {
    let directory = directory_with(&["security.txt"]);
    let router = router(StaticFilesConfig {
        route_prefix: "/.well-known".to_string(),
        ..config(directory.path())
    });

    assert_served(&router, "/.well-known/security.txt").await;
}

#[cfg(unix)]
mod symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    #[tokio::test]
    async fn a_link_that_leaves_the_directory_is_not_followed() {
        let outside = directory_with(&["secret.txt", "index.html"]);
        let directory = directory_with(&["visible.txt", "docs/visible.txt"]);
        symlink(outside.path().join("secret.txt"), directory.path().join("file.txt")).expect("file link");
        symlink(outside.path(), directory.path().join("linked")).expect("directory link");
        symlink(
            outside.path().join("index.html"),
            directory.path().join("docs/index.html"),
        )
        .expect("index link");
        let router = router(config(directory.path()));

        assert_served(&router, "/static/visible.txt").await;
        for uri in [
            "/static/file.txt",
            "/static/linked/secret.txt",
            "/static/linked/",
            "/static/linked",
            "/static/docs/",
        ] {
            assert_hidden(&router, uri).await;
        }
    }

    /// The names share a string prefix, so a comparison of strings instead of segments would pass it.
    #[tokio::test]
    async fn a_link_to_a_sibling_with_the_same_prefix_is_not_followed() {
        let parent = directory_with(&["site/visible.txt", "site-private/secret.txt"]);
        symlink("../site-private/secret.txt", parent.path().join("site/file.txt")).expect("link");
        let router = router(config(&parent.path().join("site")));

        assert_served(&router, "/static/visible.txt").await;
        assert_hidden(&router, "/static/file.txt").await;
    }

    #[tokio::test]
    async fn a_link_that_stays_in_the_directory_is_followed() {
        let directory = directory_with(&["real/file.txt", "..data/config.txt"]);
        symlink("real/file.txt", directory.path().join("file.txt")).expect("file link");
        symlink("real", directory.path().join("linked")).expect("directory link");
        symlink("..data/config.txt", directory.path().join("config.txt")).expect("link to a hidden directory");
        let router = router(config(directory.path()));

        assert_served(&router, "/static/file.txt").await;
        assert_served(&router, "/static/linked/file.txt").await;
        assert_served(&router, "/static/config.txt").await;
        assert_hidden(&router, "/static/..data/config.txt").await;
    }

    #[tokio::test]
    async fn the_directory_itself_can_be_a_link() {
        let parent = directory_with(&["release/file.txt"]);
        symlink("release", parent.path().join("current")).expect("link");
        let router = router(config(&parent.path().join("current")));

        assert_served(&router, "/static/file.txt").await;
    }

    #[tokio::test]
    async fn external_links_can_be_allowed_without_allowing_dotfiles() {
        let outside = directory_with(&["shared.txt"]);
        let directory = directory_with(&[".env"]);
        symlink(outside.path().join("shared.txt"), directory.path().join("file.txt")).expect("link");
        let router = router(StaticFilesConfig {
            allow_external_symlinks: true,
            ..config(directory.path())
        });

        assert_served(&router, "/static/file.txt").await;
        assert_hidden(&router, "/static/.env").await;
    }
}

#[test]
fn a_directory_that_cannot_be_served_is_rejected_at_startup() {
    let directory = directory_with(&["file.txt"]);

    for name in ["missing", "file.txt"] {
        let path = directory.path().join(name);
        let error = try_router(config(&path)).expect_err("the path is not a directory");
        assert!(error.to_string().contains(&*path.to_string_lossy()), "{error}");
    }
}

#[test]
fn a_prefix_that_axum_would_panic_on_is_rejected_at_startup() {
    let directory = directory_with(&["file.txt"]);

    for route_prefix in ["", "/", "static"] {
        let error = try_router(StaticFilesConfig {
            route_prefix: route_prefix.to_string(),
            ..config(directory.path())
        })
        .expect_err("the prefix is not valid");
        assert!(error.to_string().contains("static_files.route_prefix"), "{error}");
    }
}

/// A binding constructor can be called without these two, because the type has a `Default`.
#[test]
fn a_missing_prefix_or_directory_is_rejected_at_startup() {
    let error = try_router(StaticFilesConfig::default()).expect_err("there is no prefix");
    assert!(error.to_string().contains("static_files.route_prefix"), "{error}");

    try_router(config(Path::new(""))).expect_err("there is no directory");
}

#[test]
fn the_settings_are_off_when_they_are_absent() {
    let parsed: StaticFilesConfig =
        serde_json::from_value(json!({ "directory": "public", "route_prefix": "/static" })).expect("config");

    for config in [parsed, StaticFilesConfig::default()] {
        assert!(config.index_file);
        assert!(!config.allow_well_known);
        assert!(!config.allow_external_symlinks);
    }
}

#[tokio::test]
async fn fixtures_hold_against_the_framework() {
    let fixtures = load_fixture("fixtures/static_files.json").expect("static files fixtures");
    let fixtures = fixtures.as_array().expect("fixture array");
    assert_eq!(fixtures.len(), 6, "update the count together with the fixtures");

    for fixture in fixtures {
        assert_fixture(fixture).await;
    }
}

async fn assert_fixture(fixture: &Value) {
    let id = &fixture["id"];
    let http = &fixture["http"];
    let settings = &http["handler"]["middleware"]["static_files"][0];
    let directory = tempfile::tempdir().expect("temp dir");
    for file in settings["files"].as_array().expect("files") {
        write_file(
            directory.path(),
            file["path"].as_str().expect("path"),
            file["content"].as_str().expect("content"),
        );
    }

    let mut settings = settings.clone();
    // `files` describes the directory of the fixture, and is not a setting. ~keep
    settings.as_object_mut().expect("static files settings").remove("files");
    settings["directory"] = json!(directory.path());
    let router = router(serde_json::from_value(settings).expect("static files config"));
    let method: Method = http["request"]["method"]
        .as_str()
        .expect("method")
        .parse()
        .expect("method");
    let uri = http["request"]["path"].as_str().expect("path");
    let (status, headers, body) = send(&router, method, uri).await;

    let expected = &http["expected_response"];
    assert_eq!(json!(status.as_u16()), expected["status_code"], "{id}");
    match &expected["body"] {
        Value::Null => {}
        Value::String(text) => assert_eq!(&body, text, "{id}"),
        document => {
            let actual: Value = serde_json::from_str(&body).expect("a JSON body");
            assert_eq!(&actual, document, "{id}");
        }
    }
    for (name, value) in expected["headers"].as_object().into_iter().flatten() {
        let actual = headers.get(name).map(|value| value.to_str().expect("text header"));
        if value == "<<absent>>" {
            assert_eq!(actual, None, "{id}: {name}");
        } else if name == header::CONTENT_TYPE.as_str() {
            let essence = actual.and_then(|value| value.split(';').next());
            assert_eq!(essence, value.as_str(), "{id}: {name}");
        } else {
            assert_eq!(actual, value.as_str(), "{id}: {name}");
        }
    }
}
