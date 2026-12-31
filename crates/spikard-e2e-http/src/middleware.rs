//! The middleware vocabulary of a fixture's `handler.middleware` block.
//!
//! alef rejects an unknown middleware name but passes the settings inside each block through, or drops
//! them. A misspelled setting would then leave a route without the behaviour its test is about, so the
//! settings are checked here against the raw fixture. ~keep

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::HarnessError;

/// One entry of the vocabulary. Mirrored by `fixtures/schema.json`.
#[derive(Debug, Clone, Copy)]
pub struct MiddlewareSpec {
    /// Key in `handler.middleware`.
    pub name: &'static str,
    /// Settings that configure the framework.
    pub settings: &'static [&'static str],
    /// Settings that only drive the test client. The harness never sees them.
    pub client_settings: &'static [&'static str],
    /// Settings the block is meaningless without.
    pub required: &'static [&'static str],
}

const fn spec(name: &'static str, settings: &'static [&'static str]) -> MiddlewareSpec {
    MiddlewareSpec {
        name,
        settings,
        client_settings: &[],
        required: &[],
    }
}

/// Every middleware a fixture can configure.
pub const MIDDLEWARE: [MiddlewareSpec; 15] = [
    spec("api_key_auth", &["keys", "header_name", "query_parameter"]),
    spec(
        "authorization",
        &[
            "required_role",
            "required_roles",
            "required_scopes",
            "required_permissions",
            "require_all",
        ],
    ),
    spec(
        "background_tasks",
        &["enabled", "max_concurrent_tasks", "drain_timeout_secs"],
    ),
    MiddlewareSpec {
        required: &["max_bytes"],
        ..spec("body_limit", &["max_bytes"])
    },
    spec("compression", &["gzip", "brotli", "min_size", "quality"]),
    spec(
        "cors",
        &[
            "allowed_origins",
            "allowed_methods",
            "allowed_headers",
            "expose_headers",
            "max_age",
            "allow_credentials",
        ],
    ),
    spec(
        "graphql",
        &[
            "enabled",
            "schema",
            "response_data",
            "introspection",
            "max_complexity",
            "max_depth",
            "field_errors",
            "schema_type",
            "complexity_limit",
            "depth_limit",
            "endpoint",
        ],
    ),
    spec("jwt_auth", &["algorithm", "key", "audience", "issuer", "leeway_secs"]),
    spec(
        "lifecycle_hooks",
        &["on_request", "pre_validation", "pre_handler", "on_response", "on_error"],
    ),
    spec("openrpc", &["enabled", "spec"]),
    MiddlewareSpec {
        client_settings: &["warmup_requests", "warmup_expect_status", "sleep_ms_between"],
        ..spec(
            "rate_limit",
            &[
                "requests",
                "period_ms",
                "burst",
                "key",
                "max_keys",
                "ipv6_prefix_length",
            ],
        )
    },
    MiddlewareSpec {
        required: &["enabled"],
        ..spec("request_id", &["enabled"])
    },
    MiddlewareSpec {
        required: &["seconds"],
        ..spec("request_timeout", &["seconds"])
    },
    spec(
        "static_files",
        &[
            "route_prefix",
            "files",
            "index_file",
            "cache_control",
            "allow_well_known",
        ],
    ),
    spec("websocket", &["enabled"]),
];

/// Check a fixture's `handler.middleware` block, as written in the fixture file.
///
/// # Errors
///
/// Returns an error for a middleware or a setting outside the vocabulary, and for a block without a
/// setting it needs.
pub fn check(fixture: &str, middleware: &BTreeMap<String, Value>) -> Result<(), HarnessError> {
    for (name, config) in middleware.iter().filter(|(_, config)| !config.is_null()) {
        let Some(spec) = MIDDLEWARE.iter().find(|spec| spec.name == name) else {
            return Err(HarnessError::UnknownMiddleware {
                fixture: fixture.to_owned(),
                middleware: name.clone(),
            });
        };
        let blocks = config.as_array().map_or(std::slice::from_ref(config), Vec::as_slice);
        for block in blocks {
            check_block(fixture, spec, block)?;
        }
    }
    Ok(())
}

fn check_block(fixture: &str, spec: &MiddlewareSpec, block: &Value) -> Result<(), HarnessError> {
    let keys = block.as_object().map(|map| map.keys()).into_iter().flatten();
    for key in keys {
        if !spec.settings.contains(&key.as_str()) && !spec.client_settings.contains(&key.as_str()) {
            return Err(HarnessError::UnknownMiddlewareSetting {
                fixture: fixture.to_owned(),
                middleware: spec.name,
                setting: key.clone(),
            });
        }
    }
    for &key in spec.required {
        if block.get(key).is_none_or(Value::is_null) {
            return Err(HarnessError::MissingMiddlewareSetting {
                fixture: fixture.to_owned(),
                middleware: spec.name,
                setting: key,
            });
        }
    }
    Ok(())
}
