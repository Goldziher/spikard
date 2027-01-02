//! Which `RouteBuilder` setter each `App` template offers, and why a template offers none.
//!
//! The `App` templates list the route options by hand. The tests fail when the core gets a setter that
//! [`ROUTE_OPTIONS`] does not name, or when a template no longer has an option that the table claims.

/// The state of one setter in one binding.
enum Support {
    /// The template of the binding contains this text, which forwards the setter.
    Offered(&'static str),
    /// The binding has no option, for this reason.
    Missing(&'static str),
}

use Support::{Missing, Offered};

/// The bindings, in the order of the columns of [`ROUTE_OPTIONS`], with their `App` templates.
const BINDINGS: [(&str, &str); 5] = [
    ("python", include_str!("templates/pyo3/app.py.jinja")),
    ("node", include_str!("templates/napi/app.cjs.jinja")),
    ("ruby", include_str!("templates/magnus/app.rb.jinja")),
    ("elixir", include_str!("templates/rustler/app.ex.jinja")),
    ("php", include_str!("templates/php/app.php.jinja")),
];

/// A Rust type parameter cannot cross a binding; the `_json` setter carries the option.
const GENERIC: [Support; 5] = [
    Missing("generic over a Rust type"),
    Missing("generic over a Rust type"),
    Missing("generic over a Rust type"),
    Missing("generic over a Rust type"),
    Missing("generic over a Rust type"),
];

const TODO: Support = Missing("not offered yet (#456)");
const NAMES_HANDLER: Support = Missing("the binding does not name handlers (#456)");
const JSONRPC: Support = Missing("no option for JSON-RPC methods yet (#456)");
const ASYNC: Support = Missing("the binding decides how its handlers run");
const TOOLS: Support = Missing("tool metadata is tracked in #359");
const DEPENDENCIES: Support = Missing("dependencies are tracked in #236");

/// Every public setter of `RouteBuilder` with its state in each of [`BINDINGS`].
#[rustfmt::skip]
const ROUTE_OPTIONS: &[(&str, [Support; 5])] = &[
    ("handler_name", [Offered("builder.handler_name("), NAMES_HANDLER, Offered("builder.handler_name("), Offered("RouteBuilder.handler_name("), NAMES_HANDLER]),
    ("request_body", GENERIC),
    ("response_body", GENERIC),
    ("params", GENERIC),
    ("request_schema_json", [Offered("builder.request_schema_json("), Offered(".requestSchemaJson("), Offered("builder.request_schema_json("), Offered("RouteBuilder.request_schema_json("), Offered("->requestSchemaJson(")]),
    ("response_schema_json", [Offered("builder.response_schema_json("), TODO, TODO, Offered("RouteBuilder.response_schema_json("), TODO]),
    ("params_schema_json", [Offered("builder.params_schema_json("), Offered(".paramsSchemaJson("), Offered("builder.params_schema_json("), Offered("RouteBuilder.params_schema_json("), TODO]),
    ("file_params_json", [TODO, TODO, TODO, Offered("RouteBuilder.file_params_json("), TODO]),
    ("cors", [Offered("\n    \"cors\",\n"), Offered("\n  cors: "), Offered("\n      cors\n"), Offered("RouteBuilder.cors("), Offered("'cors' =>")]),
    ("compression", [Offered("\n    \"compression\",\n"), Offered("\n  compression: "), Offered("\n      compression\n"), Offered("RouteBuilder.compression("), Offered("'compression' =>")]),
    ("body_limit", [Offered("\n    \"body_limit\",\n"), Offered("\n  bodyLimit: "), Offered("\n      body_limit\n"), Offered("RouteBuilder.body_limit("), Offered("'bodyLimit' =>")]),
    ("multipart", [Offered("\n    \"multipart\",\n"), Offered("\n  multipart: "), Offered("\n      multipart\n"), Offered("RouteBuilder.multipart("), Offered("'multipart' =>")]),
    ("request_timeout", [Offered("\n    \"request_timeout\",\n"), Offered("\n  requestTimeout: "), Offered("\n      request_timeout\n"), Offered("RouteBuilder.request_timeout("), Offered("'requestTimeout' =>")]),
    ("stream_idle_timeout_ms", [Offered("\n    \"stream_idle_timeout_ms\",\n"), Offered("\n  streamIdleTimeoutMs: "), Offered("\n      stream_idle_timeout_ms\n"), Offered("RouteBuilder.stream_idle_timeout_ms("), Offered("'streamIdleTimeoutMs' =>")]),
    ("rate_limit", [Offered("\n    \"rate_limit\",\n"), Offered("\n  rateLimit: "), Offered("\n      rate_limit\n"), Offered("RouteBuilder.rate_limit("), Offered("'rateLimit' =>")]),
    ("request_id", [Offered("\n    \"request_id\",\n"), Offered("\n  requestId: "), Offered("\n      request_id\n"), Offered("RouteBuilder.request_id("), Offered("'requestId' =>")]),
    ("jwt_auth", [Offered("\n    \"jwt_auth\",\n"), Offered("\n  jwtAuth: "), Offered("\n      jwt_auth\n"), Offered("RouteBuilder.jwt_auth("), Offered("'jwtAuth' =>")]),
    ("api_key_auth", [Offered("\n    \"api_key_auth\",\n"), Offered("\n  apiKeyAuth: "), Offered("\n      api_key_auth\n"), Offered("RouteBuilder.api_key_auth("), Offered("'apiKeyAuth' =>")]),
    ("authorization", [Offered("\n    \"authorization\",\n"), Offered("\n  authorization: "), Offered("\n      authorization\n"), Offered("RouteBuilder.authorization("), Offered("'authorization' =>")]),
    ("lifecycle_hooks", [Offered("\n    \"lifecycle_hooks\",\n"), Offered("\n  lifecycleHooks: "), Offered("\n      lifecycle_hooks\n"), TODO, Offered("'lifecycleHooks' =>")]),
    ("jsonrpc_method", [JSONRPC, JSONRPC, JSONRPC, Offered("RouteBuilder.jsonrpc_method("), JSONRPC]),
    ("openrpc_spec", [Offered("builder.openrpc_spec("), Offered("\n  openrpcSpec: "), Offered("builder.openrpc_spec("), Offered("RouteBuilder.openrpc_spec("), Offered("'openrpcSpec' =>")]),
    ("tool", [TOOLS, TOOLS, TOOLS, TOOLS, TOOLS]),
    ("sync", [Offered("builder.sync()"), ASYNC, ASYNC, ASYNC, ASYNC]),
    ("handler_dependencies", [DEPENDENCIES, DEPENDENCIES, DEPENDENCIES, DEPENDENCIES, DEPENDENCIES]),
];

#[cfg(test)]
mod tests {
    use super::{BINDINGS, ROUTE_OPTIONS, Support};
    use std::collections::BTreeSet;

    const CORE: &str = include_str!("../../spikard/src/lib.rs");

    /// The names of the public methods of `impl RouteBuilder`, without the constructor.
    fn core_setters() -> BTreeSet<&'static str> {
        let (_, rest) = CORE.split_once("\nimpl RouteBuilder {").expect("impl RouteBuilder");
        let (body, _) = rest.split_once("\n}\n").expect("the end of impl RouteBuilder");
        body.lines()
            .filter_map(|line| {
                let line = line.trim_start();
                line.strip_prefix("pub fn ")
                    .or_else(|| line.strip_prefix("pub const fn "))
            })
            .filter_map(|signature| signature.split(['(', '<']).next())
            .filter(|&name| name != "new")
            .collect()
    }

    #[test]
    fn the_table_names_every_route_builder_setter() {
        let table: BTreeSet<_> = ROUTE_OPTIONS.iter().map(|(setter, _)| *setter).collect();
        assert_eq!(table, core_setters());
        assert_eq!(table.len(), ROUTE_OPTIONS.len(), "a setter is listed twice");
    }

    /// The body of the `MIDDLEWARE_SHAPES` table of the Node template.
    fn node_middleware_shapes(template: &str) -> &str {
        let (_, rest) = template
            .split_once("const MIDDLEWARE_SHAPES = {")
            .expect("MIDDLEWARE_SHAPES");
        rest.split_once("\n};").expect("the end of MIDDLEWARE_SHAPES").0
    }

    #[test]
    fn each_template_matches_the_table() {
        for (setter, support) in ROUTE_OPTIONS {
            for ((binding, template), support) in BINDINGS.iter().zip(support) {
                match support {
                    Support::Offered(text) => {
                        // The Node server settings repeat route keys, so a route key must be in its own table.
                        let searched = if text.starts_with("\n  ") && text.ends_with(": ") {
                            node_middleware_shapes(template)
                        } else {
                            template
                        };
                        assert!(searched.contains(text), "{binding} does not offer `{setter}`");
                    }
                    Support::Missing(reason) => assert!(!reason.is_empty(), "{binding} `{setter}` has no reason"),
                }
            }
        }
    }
}
