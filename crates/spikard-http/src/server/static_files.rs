//! Static files: `ServeDir` over a backend that stays inside the configured directory.
//!
//! The rules are checked in the backend because it receives the path that `ServeDir` opens, decoded
//! and with `index.html` appended. A check of the request path would have to decode it the same way. ~keep

use super::method_not_allowed;
use crate::StaticFilesConfig;
use crate::error::{BuildError, ConfigError, Error};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::uri::PathAndQuery;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use axum::routing::{MethodRouter, any};
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;
use tower_http::services::ServeDir;
use tower_http::services::fs::{Backend, DefaultServeDirFallback, TokioBackend, TokioFile};

const WELL_KNOWN: &str = ".well-known";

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
/// Returns [`BuildError::StaticFiles`] if a directory does not exist or cannot be read, and
/// [`BuildError::Config`] if a route prefix or a `Cache-Control` value is not valid.
pub(crate) fn endpoint(config: &StaticFilesConfig) -> Result<StaticFilesEndpoint, BuildError> {
    let prefix = config.route_prefix.as_str();
    if !prefix.starts_with('/') || prefix == "/" {
        return Err(BuildError::Config(ConfigError::InvalidValue {
            field: "static_files.route_prefix".to_string(),
            reason: format!("`{prefix}` must start with `/` and name at least one segment"),
        }));
    }

    let directory = prefix.strip_suffix('/').unwrap_or(prefix);
    let mut templates = vec![format!("{directory}/"), format!("{directory}/{{*path}}")];
    if !prefix.ends_with('/') {
        templates.push(prefix.to_string());
    }

    let files = Arc::new(StaticFiles {
        directory: serve_dir(config)?,
        prefix_segments: directory.matches('/').count(),
        cache_control: cache_control(config)?,
    });
    tracing::debug!(directory = %config.directory, route = prefix, "Serving static files");
    Ok(StaticFilesEndpoint {
        templates,
        service: any(serve).with_state(files),
    })
}

struct StaticFiles {
    directory: ServeDir<DefaultServeDirFallback, ConfinedBackend>,
    /// Number of segments of the request path that belong to the route prefix
    prefix_segments: usize,
    cache_control: Option<HeaderValue>,
}

fn serve_dir(config: &StaticFilesConfig) -> Result<ServeDir<DefaultServeDirFallback, ConfinedBackend>, BuildError> {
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
    let serve_dir = ServeDir::with_backend(root, backend);
    Ok(if config.index_file {
        serve_dir.append_index_html_on_directories(true)
    } else {
        serve_dir
    })
}

fn cache_control(config: &StaticFilesConfig) -> Result<Option<HeaderValue>, ConfigError> {
    config
        .cache_control
        .as_deref()
        .map(HeaderValue::from_str)
        .transpose()
        .map_err(|error| ConfigError::InvalidValue {
            field: "static_files.cache_control".to_string(),
            reason: format!("Invalid cache-control header: {error}"),
        })
}

async fn serve(State(files): State<Arc<StaticFiles>>, mut request: Request) -> Response {
    let Some(uri) = without_prefix(request.uri(), files.prefix_segments) else {
        return Error::RouteNotFound.into_axum();
    };
    *request.uri_mut() = uri;

    let Ok(response) = files.directory.clone().oneshot(request).await;
    let mut response = with_problem_body(response.map(Body::new)).await;
    if let Some(value) = &files.cache_control {
        response.headers_mut().insert(header::CACHE_CONTROL, value.clone());
    }
    response
}

/// `uri` without the first `segments` segments of its path. The router has matched them already.
///
/// It counts segments and does not compare text, because a prefix can hold parameters.
fn without_prefix(uri: &Uri, segments: usize) -> Option<Uri> {
    let rest = uri
        .path()
        .match_indices('/')
        .nth(segments)
        .and_then(|(index, _)| uri.path().get(index..))
        .unwrap_or("/");
    let path_and_query = uri
        .query()
        .map_or_else(|| rest.to_string(), |query| format!("{rest}?{query}"));

    let mut parts = uri.clone().into_parts();
    parts.path_and_query = Some(PathAndQuery::try_from(path_and_query).ok()?);
    Uri::from_parts(parts).ok()
}

/// Give a bare error response of `ServeDir` a problem body.
async fn with_problem_body(response: Response) -> Response {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefix_leaves_the_path_and_the_query_stays() {
        for (uri, segments, expected) in [
            ("/static", 1, "/"),
            ("/static/", 1, "/"),
            ("/static?v=1", 1, "/?v=1"),
            ("/static/css/site.css?v=1", 1, "/css/site.css?v=1"),
            ("/a/b/c%2Fd", 2, "/c%2Fd"),
            ("http://example.com/static/a.txt", 1, "http://example.com/a.txt"),
        ] {
            let rest = without_prefix(&Uri::from_static(uri), segments).expect("a valid URI");
            assert_eq!(rest, expected, "{uri}");
        }
    }

    #[test]
    fn a_directory_is_served_at_its_prefix_and_below_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let templates = |route_prefix: &str| {
            let config = StaticFilesConfig {
                directory: directory.path().to_string_lossy().into_owned(),
                route_prefix: route_prefix.to_string(),
                ..StaticFilesConfig::default()
            };
            endpoint(&config).expect("a directory that exists").templates
        };

        assert_eq!(templates("/static"), ["/static/", "/static/{*path}", "/static"]);
        assert_eq!(templates("/static/"), ["/static/", "/static/{*path}"]);
    }
}
