//! The closed vocabulary that tells a harness what a fixture's handler does.
//!
//! A harness never sees `expected_response`: that block belongs to the test assertion. It gets a
//! [`Behaviour`] instead, so a response the framework is responsible for (a validation problem, a
//! CORS preflight, a 429) can only come from the framework. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::HarnessError;

const DEFAULT_STATUS: u16 = 200;

const fn default_status() -> u16 {
    DEFAULT_STATUS
}

/// The part of the validated input that an [`Behaviour::Echo`] handler returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EchoSource {
    /// The parsed request body.
    Body,
    /// Every declared parameter after validation and coercion.
    Params,
    /// Path parameters as they were matched.
    PathParams,
    /// Query parameters as they were parsed.
    QueryParams,
    /// Request headers.
    Headers,
    /// Request cookies.
    Cookies,
    /// Claims of the verified JSON Web Token.
    Claims,
}

impl EchoSource {
    /// The key of the handler's request object that holds this input.
    #[must_use]
    pub const fn request_key(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Params => "validated_params",
            Self::PathParams => "path_params",
            Self::QueryParams => "query_params",
            Self::Headers => "headers",
            Self::Cookies => "cookies",
            Self::Claims => "claims",
        }
    }
}

/// What a fixture's handler does. Mirrored by `fixtures/schema.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Behaviour {
    /// Return one part of the validated input as the response body.
    Echo {
        /// Input to return.
        from: EchoSource,
        /// Response status.
        #[serde(default = "default_status")]
        status: u16,
        /// Headers the handler sets.
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    /// Return a value that does not depend on the request.
    Fixed {
        /// Response status.
        #[serde(default = "default_status")]
        status: u16,
        /// Response body.
        #[serde(default)]
        body: Option<serde_json::Value>,
        /// Headers the handler sets.
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    /// Raise an error with the language's own error mechanism.
    Raise {
        /// Error name.
        error: String,
        /// Error message.
        message: String,
    },
    /// Wait, then answer like [`Behaviour::Fixed`].
    Sleep {
        /// How long to wait, in milliseconds.
        ms: u64,
        /// Response status.
        #[serde(default = "default_status")]
        status: u16,
        /// Response body.
        #[serde(default)]
        body: Option<serde_json::Value>,
        /// Headers the handler sets.
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    /// Emit chunks through the binding's streaming response.
    Stream {
        /// Media type of the stream.
        content_type: String,
        /// Chunks, in order.
        chunks: Vec<String>,
    },
    /// Answer with what the named hooks recorded on the request.
    RecordHook {
        /// Hook names, in the order they must run.
        hooks: Vec<String>,
    },
    /// Answer with the values the framework injected.
    ReadDependency {
        /// Dependency keys.
        keys: Vec<String>,
    },
}

impl Behaviour {
    /// Every `kind`, as spelled in a fixture.
    pub const KINDS: [&'static str; 7] = [
        "echo",
        "fixed",
        "raise",
        "sleep",
        "stream",
        "record_hook",
        "read_dependency",
    ];

    /// The behaviour as a harness receives it.
    ///
    /// Bodies travel as JSON text (`body_json`): several languages lose `5.0` versus `5`, or `{}`
    /// versus `[]`, when a body is decoded as part of the surrounding document. ~keep
    #[must_use]
    pub fn payload(&self) -> serde_json::Value {
        use serde_json::json;
        let answer =
            |kind: &str, status: &u16, body: &Option<serde_json::Value>, headers: &BTreeMap<String, String>| {
                json!({
                    "kind": kind,
                    "status": status,
                    "headers": headers,
                    "body_json": body.as_ref().map_or_else(|| "null".to_owned(), ToString::to_string),
                })
            };
        match self {
            Self::Echo { from, status, headers } => {
                json!({ "kind": "echo", "from": from.request_key(), "status": status, "headers": headers })
            }
            Self::Fixed { status, body, headers } => answer("fixed", status, body, headers),
            Self::Sleep {
                ms,
                status,
                body,
                headers,
            } => {
                let mut value = answer("sleep", status, body, headers);
                value["ms"] = json!(ms);
                value
            }
            Self::Raise { error, message } => json!({ "kind": "raise", "error": error, "message": message }),
            Self::Stream { content_type, chunks } => {
                json!({ "kind": "stream", "content_type": content_type, "chunks": chunks })
            }
            Self::RecordHook { hooks } => json!({ "kind": "record_hook", "hooks": hooks }),
            Self::ReadDependency { keys } => json!({ "kind": "read_dependency", "keys": keys }),
        }
    }
}

/// A framework feature a fixture needs beyond its `handler` block. Mirrored by `fixtures/schema.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Feature {
    BackgroundTasks,
    DependencyInjection,
    Graphql,
    Grpc,
    Jsonrpc,
    LifecycleHooks,
    MultipartPartHeaders,
    Openapi,
    Openrpc,
    ServerConfig,
    StaticFiles,
    Streaming,
    Websocket,
}

/// The keys spikard adds to one alef fixture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FixtureSpec {
    /// What the handler does.
    pub behaviour: Option<Behaviour>,
    /// Features needed beyond the `handler` block.
    pub features: BTreeSet<Feature>,
}

#[derive(Default, Deserialize)]
struct RawHttp {
    #[serde(default)]
    handler: RawHandler,
}

#[derive(Default, Deserialize)]
struct RawHandler {
    #[serde(default)]
    middleware: Option<BTreeMap<String, serde_json::Value>>,
}

#[derive(Deserialize)]
struct RawFixture {
    id: String,
    #[serde(default)]
    http: Option<RawHttp>,
    #[serde(default)]
    behaviour: Option<Behaviour>,
    #[serde(default)]
    features: BTreeSet<Feature>,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct RawFile(Vec<RawFixture>);

/// The behaviours of every fixture, by fixture id.
///
/// alef's own `Fixture` drops keys it does not know, so the files are read a second time here. ~keep
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    specs: BTreeMap<String, FixtureSpec>,
}

impl Catalogue {
    /// Read every fixture file in `dir`, skipping `schema.json` and `_*` like alef does.
    ///
    /// # Errors
    ///
    /// Returns an error if a file cannot be read or parsed, uses a value outside the closed
    /// vocabulary, has an HTTP fixture without a behaviour, or configures middleware that no harness
    /// would apply.
    pub fn load(dir: &Path) -> Result<Self, HarnessError> {
        let read_error = |source| HarnessError::Read {
            path: dir.to_path_buf(),
            source,
        };
        let mut catalogue = Self::default();
        for entry in std::fs::read_dir(dir).map_err(read_error)? {
            let path = entry.map_err(read_error)?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if path.is_dir() {
                catalogue.specs.extend(Self::load(&path)?.specs);
                continue;
            }
            if name == "schema.json" || name.starts_with('_') || path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let text = std::fs::read_to_string(&path).map_err(|source| HarnessError::Read {
                path: path.clone(),
                source,
            })?;
            catalogue.add_file(&path, &text)?;
        }
        Ok(catalogue)
    }

    /// Add the fixtures of one file.
    ///
    /// # Errors
    ///
    /// See [`Catalogue::load`].
    pub fn add_file(&mut self, path: &Path, text: &str) -> Result<(), HarnessError> {
        let RawFile(fixtures) = parse_file(text).map_err(|source| HarnessError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        for fixture in fixtures {
            if let Some(http) = &fixture.http {
                if fixture.behaviour.is_none() {
                    return Err(HarnessError::MissingBehaviour { fixture: fixture.id });
                }
                if let Some(middleware) = &http.handler.middleware {
                    crate::middleware::check(&fixture.id, middleware)?;
                }
            }
            self.specs.insert(
                fixture.id,
                FixtureSpec {
                    behaviour: fixture.behaviour,
                    features: fixture.features,
                },
            );
        }
        Ok(())
    }

    /// The entry for a fixture id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&FixtureSpec> {
        self.specs.get(id)
    }
}

/// alef accepts a file with one fixture object as well as one with an array.
fn parse_file(text: &str) -> Result<RawFile, serde_json::Error> {
    if text.trim_start().starts_with('{') {
        serde_json::from_str::<RawFixture>(text).map(|fixture| RawFile(vec![fixture]))
    } else {
        serde_json::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(text: &str) -> Result<Catalogue, HarnessError> {
        let mut catalogue = Catalogue::default();
        catalogue.add_file(Path::new("sample.json"), text).map(|()| catalogue)
    }

    #[test]
    fn unknown_behaviour_kind_is_rejected() {
        let error = add(r#"[{"id":"a","http":{},"behaviour":{"kind":"improvise"}}]"#).unwrap_err();
        assert!(matches!(error, HarnessError::Parse { .. }), "{error}");
        assert!(error.to_string().contains("improvise"), "{error}");
    }

    #[test]
    fn unknown_behaviour_field_is_rejected() {
        let error = add(r#"[{"id":"a","http":{},"behaviour":{"kind":"fixed","expected":1}}]"#).unwrap_err();
        assert!(matches!(error, HarnessError::Parse { .. }), "{error}");
    }

    #[test]
    fn unknown_feature_is_rejected() {
        let error = add(r#"[{"id":"a","features":["teleport"]}]"#).unwrap_err();
        assert!(matches!(error, HarnessError::Parse { .. }), "{error}");
    }

    #[test]
    fn http_fixture_without_behaviour_is_rejected() {
        let error = add(r#"[{"id":"a","http":{}}]"#).unwrap_err();
        assert_eq!(error.to_string(), "fixture `a` has an `http` block but no `behaviour`");
    }

    fn add_middleware(middleware: &str) -> Result<Catalogue, HarnessError> {
        add(&format!(
            r#"[{{"id":"a","http":{{"handler":{{"middleware":{middleware}}}}},"behaviour":{{"kind":"fixed"}}}}]"#
        ))
    }

    #[test]
    fn unknown_middleware_is_rejected() {
        let error = add_middleware(r#"{"teleport":{}}"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "fixture `a` configures unknown middleware `teleport`"
        );
    }

    #[test]
    fn unknown_middleware_setting_is_rejected() {
        let error = add_middleware(r#"{"cors":{"allowed_origin":["https://example.com"]}}"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "fixture `a` has unknown setting `allowed_origin` in its `cors` middleware"
        );
    }

    #[test]
    fn unknown_setting_in_a_middleware_list_is_rejected() {
        let error = add_middleware(r#"{"static_files":[{"route_prefix":"/public","index":true}]}"#).unwrap_err();
        assert!(
            matches!(error, HarnessError::UnknownMiddlewareSetting { .. }),
            "{error}"
        );
    }

    #[test]
    fn middleware_without_its_value_is_rejected() {
        let error = add_middleware(r#"{"body_limit":{}}"#).unwrap_err();
        assert_eq!(
            error.to_string(),
            "fixture `a` configures `body_limit` middleware without `max_bytes`"
        );
    }

    #[test]
    fn known_and_absent_middleware_is_accepted() {
        add_middleware(r#"{"cors":null,"rate_limit":{"requests":1,"warmup_requests":3}}"#).unwrap();
        add_middleware("null").unwrap();
    }

    #[test]
    fn body_text_keeps_the_float_and_empty_object_spelling() {
        let behaviour: Behaviour = serde_json::from_str(r#"{"kind":"fixed","body":{"price":5.0,"meta":{}}}"#).unwrap();
        let body: serde_json::Value = serde_json::from_str(behaviour.payload()["body_json"].as_str().unwrap()).unwrap();
        assert_eq!(behaviour.payload()["status"], 200);
        assert_eq!(body, serde_json::json!({"price": 5.0, "meta": {}}));
        assert!(behaviour.payload()["body_json"].as_str().unwrap().contains("5.0"));
    }
}
