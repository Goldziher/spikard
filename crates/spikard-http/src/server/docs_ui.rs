//! Swagger UI and ReDoc pages for the OpenAPI document.
//!
//! The pages load their assets from a CDN, so each asset has an exact version and an integrity hash:
//! a browser refuses a file that is not the published one. `scripts/docs_ui_assets.py` checks and
//! updates the pins; it reads the [`Asset`] constants in this file, so keep their layout. ~keep

use crate::OpenApiConfig;
use axum::Router as AxumRouter;
use axum::response::Html;
use axum::routing::{MethodRouter, get};

/// A file of an npm package, served by unpkg.
struct Asset {
    package: &'static str,
    version: &'static str,
    file: &'static str,
    /// Subresource Integrity value of the file.
    integrity: &'static str,
}

const SWAGGER_UI_CSS: Asset = Asset {
    package: "swagger-ui-dist",
    version: "5.36.0",
    file: "swagger-ui.css",
    integrity: "sha384-z/AtSaOHGn5MJ5auAHXUypohywlIWLBZo1jeGmhdpVIbCnFhxAH92cwdV41oyINc",
};

const SWAGGER_UI_JS: Asset = Asset {
    package: "swagger-ui-dist",
    version: "5.36.0",
    file: "swagger-ui-bundle.js",
    integrity: "sha384-fUpRgC19yPykTqzdrUbdAg8NTiu16NEKf9U12J+IJWCg8/1mEI8f2+PEIz60Wyd+",
};

const REDOC_JS: Asset = Asset {
    package: "redoc",
    version: "2.5.4",
    file: "bundles/redoc.standalone.js",
    integrity: "sha384-w447zOpYfw/1Tv/5AK9NfHTlQIqE3RVR6KY62jCyy9zNDgO64cMwGGP1Fj0zJVf5",
};

impl Asset {
    fn url(&self) -> String {
        format!("https://unpkg.com/{}@{}/{}", self.package, self.version, self.file)
    }

    fn stylesheet(&self) -> String {
        format!(
            r#"<link rel="stylesheet" type="text/css" href="{}" integrity="{}" crossorigin="anonymous">"#,
            self.url(),
            self.integrity
        )
    }

    fn script(&self) -> String {
        format!(
            r#"<script src="{}" integrity="{}" crossorigin="anonymous"></script>"#,
            self.url(),
            self.integrity
        )
    }
}

/// Add the Swagger UI and ReDoc pages to `app`, at the paths `config` sets.
pub(crate) fn mount(app: AxumRouter, config: &OpenApiConfig) -> AxumRouter {
    pages(config)
        .into_iter()
        .fold(app, |app, (path, page)| app.route(&path, page))
}

/// The path and the endpoint of the Swagger UI page and of the ReDoc page, for the route table.
pub(crate) fn pages(config: &OpenApiConfig) -> [(String, MethodRouter); 2] {
    [
        (config.swagger_ui_path.clone(), page(swagger_ui_html(config))),
        (config.redoc_path.clone(), page(redoc_html(config))),
    ]
}

fn page(html: String) -> MethodRouter {
    get(move || async move { Html(html) })
}

fn swagger_ui_html(config: &OpenApiConfig) -> String {
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
    <title>{title} - Swagger UI</title>
    {stylesheet}
</head>
<body>
    <div id="swagger-ui"></div>
    {script}
    <script>
        SwaggerUIBundle({{
            url: {spec_url},
            dom_id: '#swagger-ui',
        }});
    </script>
</body>
</html>"#,
        title = escape_html(&config.title),
        stylesheet = SWAGGER_UI_CSS.stylesheet(),
        script = SWAGGER_UI_JS.script(),
        spec_url = script_string(&config.openapi_json_path),
    )
}

fn redoc_html(config: &OpenApiConfig) -> String {
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
    <title>{title} - Redoc</title>
</head>
<body>
    <redoc spec-url="{spec_url}"></redoc>
    {script}
</body>
</html>"#,
        title = escape_html(&config.title),
        spec_url = escape_html(&config.openapi_json_path),
        script = REDOC_JS.script(),
    )
}

/// Escape `text` for element content and for a quoted attribute value.
fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Encode `text` as a string literal inside a `<script>` element.
///
/// JSON leaves `<` as it is, and the HTML parser ends the element at `</script>` even inside a string.
fn script_string(text: &str) -> String {
    serde_json::Value::from(text)
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}
