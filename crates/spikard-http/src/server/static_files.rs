//! Static files: `ServeDir` over a backend that stays inside the configured directory.
//!
//! The rules are checked in the backend because it receives the path that `ServeDir` opens, decoded
//! and with `index.html` appended. A check of the request path would have to decode it the same way. ~keep

use super::method_not_allowed;
use crate::StaticFilesConfig;
use crate::error::{BuildError, ConfigError, Error};
use axum::Router as AxumRouter;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::MethodRouter;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use tower_http::services::ServeDir;
use tower_http::services::fs::{Backend, TokioBackend, TokioFile};
use tower_http::set_header::SetResponseHeaderLayer;

const WELL_KNOWN: &str = ".well-known";

/// Add one service for each configured directory to `app`.
///
/// # Errors
///
/// Returns [`BuildError::StaticFiles`] if a directory does not exist or cannot be read, and
/// [`BuildError::Config`] if a route prefix or a `Cache-Control` value is not valid.
pub(crate) fn mount(mut app: AxumRouter, configs: &[StaticFilesConfig]) -> Result<AxumRouter, BuildError> {
    for config in configs {
        // axum panics on these prefixes. ~keep
        if !config.route_prefix.starts_with('/') || config.route_prefix == "/" {
            return Err(BuildError::Config(ConfigError::InvalidValue {
                field: "static_files.route_prefix".to_string(),
                reason: format!(
                    "`{}` must start with `/` and name at least one segment",
                    config.route_prefix
                ),
            }));
        }
        app = app.nest_service(&config.route_prefix, router(config)?);

        tracing::debug!(
            directory = %config.directory,
            route = %config.route_prefix,
            "Serving static files"
        );
    }
    Ok(app)
}

/// A directory of static files as an entry of the route table.
pub(crate) struct StaticFilesEndpoint {
    /// `{prefix}`, `{prefix}/` and `{prefix}/{*path}`. The policy of each one is looked up by its template.
    pub(crate) templates: Vec<String>,
    /// Answers every method, and removes the prefix from the path itself. It is not nested, because `MatchedPath`
    /// has no value for a nested service.
    pub(crate) service: MethodRouter,
}

/// Prepare a directory for the route table.
///
/// # Errors
///
/// Those of [`mount`].
pub(crate) fn endpoint(config: &StaticFilesConfig) -> Result<StaticFilesEndpoint, BuildError> {
    let _ = config;
    todo!("static files as entries of the route table")
}

fn router(config: &StaticFilesConfig) -> Result<AxumRouter, BuildError> {
    let root = resolve_root(Path::new(&config.directory)).map_err(|source| BuildError::StaticFiles {
        directory: PathBuf::from(&config.directory),
        source,
    })?;

    let backend = ConfinedBackend {
        rules: Arc::new(Rules {
            root: root.clone(),
            allow_well_known: config.allow_well_known,
            allow_external_symlinks: config.allow_external_symlinks,
        }),
    };
    let mut serve_dir = ServeDir::with_backend(root, backend);
    if config.index_file {
        serve_dir = serve_dir.append_index_html_on_directories(true);
    }

    let mut router = AxumRouter::new()
        .fallback_service(serve_dir)
        .layer(axum::middleware::from_fn(render_error));
    if let Some(cache_control) = &config.cache_control {
        let value = HeaderValue::from_str(cache_control).map_err(|error| ConfigError::InvalidValue {
            field: "static_files.cache_control".to_string(),
            reason: format!("Invalid cache-control header: {error}"),
        })?;
        router = router.layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, value));
    }
    Ok(router)
}

/// Give the bare error responses of `ServeDir` a problem body.
async fn render_error(request: Request, next: Next) -> Response {
    let response = next.run(request).await;
    let status = response.status();
    if !status.is_client_error() && !status.is_server_error() {
        return response;
    }

    let mut headers = response.into_parts().0.headers;
    headers.remove(header::CONTENT_TYPE);
    headers.remove(header::CONTENT_LENGTH);

    let mut problem = match status {
        StatusCode::NOT_FOUND => Error::RouteNotFound.into_axum(),
        StatusCode::METHOD_NOT_ALLOWED => method_not_allowed().await,
        status => Error::HandlerStatus(status).into_axum(),
    };
    problem.headers_mut().extend(headers);
    problem
}

fn resolve_root(directory: &Path) -> io::Result<PathBuf> {
    let root = directory.canonicalize()?;
    if root.metadata()?.is_dir() {
        Ok(root)
    } else {
        Err(io::ErrorKind::NotADirectory.into())
    }
}

#[derive(Debug)]
struct Rules {
    /// Canonical, so that a prefix comparison with a canonical target is meaningful.
    root: PathBuf,
    allow_well_known: bool,
    allow_external_symlinks: bool,
}

impl Rules {
    /// The path to open for `path`, which `ServeDir` built by appending the request path to the root.
    ///
    /// A refusal is `NotFound`, so the response is the one for a file that does not exist.
    async fn resolve(&self, path: PathBuf) -> io::Result<PathBuf> {
        let hidden = path
            .strip_prefix(&self.root)
            .map_or(true, |relative| has_hidden_segment(relative, self.allow_well_known));
        if hidden {
            return Err(io::ErrorKind::NotFound.into());
        }
        if self.allow_external_symlinks {
            return Ok(path);
        }

        // The caller opens this canonical path and not `path`, so replacing the link after the check
        // has no effect. Replacing a directory of the canonical path with a link still does. ~keep
        let target = tokio::fs::canonicalize(&path).await?;
        let Ok(relative) = target.strip_prefix(&self.root) else {
            tracing::debug!(path = %path.display(), "Refused a symlink that leaves the static files directory");
            return Err(io::ErrorKind::NotFound.into());
        };
        // Windows opens `.env` under its short name `ENV~1` too, and only the canonical path has the
        // long name. Elsewhere a link to a dotfile is served: Kubernetes mounts a volume that way. ~keep
        if cfg!(windows) && has_hidden_segment(relative, self.allow_well_known) {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(target)
    }
}

/// Whether a segment of `relative` starts with a dot, apart from a permitted leading `.well-known`.
fn has_hidden_segment(relative: &Path, allow_well_known: bool) -> bool {
    relative.components().enumerate().any(|(index, component)| {
        let segment = component.as_os_str();
        let permitted = allow_well_known && index == 0 && segment == WELL_KNOWN;
        segment.as_encoded_bytes().starts_with(b".") && !permitted
    })
}

/// The file system, limited to what [`Rules`] permit.
#[derive(Clone, Debug)]
struct ConfinedBackend {
    rules: Arc<Rules>,
}

type BoxFuture<T> = Pin<Box<dyn Future<Output = io::Result<T>> + Send>>;

impl Backend for ConfinedBackend {
    type File = TokioFile;
    type Metadata = std::fs::Metadata;
    type OpenFuture = BoxFuture<TokioFile>;
    type MetadataFuture = BoxFuture<std::fs::Metadata>;

    fn open(&self, path: PathBuf) -> Self::OpenFuture {
        let rules = Arc::clone(&self.rules);
        Box::pin(async move { TokioBackend.open(rules.resolve(path).await?).await })
    }

    fn metadata(&self, path: PathBuf) -> Self::MetadataFuture {
        let rules = Arc::clone(&self.rules);
        Box::pin(async move { TokioBackend.metadata(rules.resolve(path).await?).await })
    }
}
