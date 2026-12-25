//! Routing, by route shape and table size, and the two ways a request can miss.
//!
//! `router` sends whole requests, in which finding the route is a small part. `route_matching` runs only the
//! lookup axum does for a request, on the same routes, so the instruction-count gate sees a slower lookup at
//! its full size.

use crate::counting;
use crate::support::{RecordingHandler, bench_requests, build_router, runtime, send};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use criterion::{BenchmarkId, Criterion};
use spikard_http::Route;
use std::collections::HashMap;
use std::hint::black_box;
use std::sync::Arc;
use tokio::runtime::Runtime;

const TABLE_SIZES: [usize; 3] = [10, 100, 1_000];
const MATCHING_TABLE_SIZE: usize = 100;
/// Lookups in one pass over the paths of a `route_matching` benchmark. The gate counts one pass.
const MATCHING_PATHS: usize = 256;

#[derive(Clone, Copy)]
enum Shape {
    Static,
    OneParam,
    ThreeParams,
}

impl Shape {
    /// Route `id` of a table has shape `ALL[id % 3]`.
    const ALL: [Self; 3] = [Self::Static, Self::OneParam, Self::ThreeParams];

    const fn label(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::OneParam => "1_param",
            Self::ThreeParams => "3_params",
        }
    }

    fn pattern(self, id: usize) -> String {
        match self {
            Self::Static => format!("/api/v1/resource-{id}/items"),
            Self::OneParam => format!("/api/v1/resource-{id}/items/{{item}}"),
            Self::ThreeParams => format!("/api/v1/resource-{id}/orgs/{{org}}/teams/{{team}}/members/{{member}}"),
        }
    }

    /// Path parameters of the request with this sequence number.
    fn params(self, sequence: usize) -> HashMap<String, String> {
        let names: &[&str] = match self {
            Self::Static => &[],
            Self::OneParam => &["item"],
            Self::ThreeParams => &["org", "team", "member"],
        };
        names
            .iter()
            .map(|name| ((*name).to_string(), format!("{name}-{sequence}")))
            .collect()
    }

    fn path(self, id: usize, sequence: usize) -> String {
        match self {
            Self::Static => self.pattern(id),
            Self::OneParam => format!("/api/v1/resource-{id}/items/item-{sequence}"),
            Self::ThreeParams => {
                format!("/api/v1/resource-{id}/orgs/org-{sequence}/teams/team-{sequence}/members/member-{sequence}")
            }
        }
    }
}

/// The path of a request that no route of a table has.
fn missing_path(size: usize, sequence: usize) -> String {
    format!("/api/v1/resource-{}/absent-{sequence}", sequence % size)
}

fn request(method: Method, path: String) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .expect("the benchmark request is valid")
}

/// Builds a table and checks that every route in it answers its own request with its own handler.
fn checked_table(runtime: &Runtime, size: usize) -> Router {
    let handlers: Vec<Arc<RecordingHandler>> = (0..size)
        .map(|id| Arc::new(RecordingHandler::new(id.to_string())))
        .collect();
    let routes = handlers
        .iter()
        .enumerate()
        .map(|(id, handler)| {
            let route = Route {
                path: Shape::ALL[id % Shape::ALL.len()].pattern(id),
                handler_name: format!("route_{id}"),
                ..Route::default()
            };
            (route, Arc::clone(handler))
        })
        .collect();
    let router = build_router(routes);

    for (id, handler) in handlers.iter().enumerate() {
        let shape = Shape::ALL[id % Shape::ALL.len()];
        let (parts, body) = send(runtime, &router, request(Method::GET, shape.path(id, 0)));
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(body, id.to_string(), "another route answered");
        assert_eq!(*handler.first_request().path_params(), shape.params(0));
    }
    router
}

/// The routes of a table in the tree axum searches. The server adds each route with a trailing slash too.
fn matching_table(size: usize) -> matchit::Router<usize> {
    let mut table = matchit::Router::new();
    for id in 0..size {
        let pattern = Shape::ALL[id % Shape::ALL.len()].pattern(id);
        table
            .insert(format!("{pattern}/"), id)
            .expect("the pattern with a slash is valid");
        table.insert(pattern, id).expect("the pattern is valid");
    }
    table
}

fn bench_matching(criterion: &mut Criterion) {
    let size = MATCHING_TABLE_SIZE;
    let table = matching_table(size);
    let mut group = criterion.benchmark_group("route_matching");

    let mut bench = |label: &str, paths: Vec<(String, Option<usize>)>| {
        for (path, route) in &paths {
            assert_eq!(table.at(path).ok().map(|found| *found.value), *route, "{path}");
        }
        let mut next = 0;
        group.bench_function(BenchmarkId::new(label, size), |bencher| {
            counting::iter(bencher, || {
                let (path, _) = &paths[next];
                next = (next + 1) % MATCHING_PATHS;
                black_box(table.at(black_box(path.as_str()))).is_ok()
            });
        });
    };

    for (offset, shape) in Shape::ALL.into_iter().enumerate() {
        let ids: Vec<usize> = (offset..size).step_by(Shape::ALL.len()).collect();
        let paths = (0..MATCHING_PATHS)
            .map(|sequence| {
                let id = ids[sequence % ids.len()];
                (shape.path(id, sequence), Some(id))
            })
            .collect();
        bench(shape.label(), paths);
    }
    let missing = (0..MATCHING_PATHS)
        .map(|sequence| (missing_path(size, sequence), None))
        .collect();
    bench("not_found", missing);

    group.finish();
}

pub fn benches(criterion: &mut Criterion) {
    bench_matching(criterion);

    let runtime = runtime();
    let mut group = criterion.benchmark_group("router");

    for size in TABLE_SIZES {
        let router = checked_table(&runtime, size);

        for (offset, shape) in Shape::ALL.into_iter().enumerate() {
            let ids: Vec<usize> = (offset..size).step_by(Shape::ALL.len()).collect();
            bench_requests(
                &mut group,
                &runtime,
                BenchmarkId::new(shape.label(), size),
                &router,
                |sequence| request(Method::GET, shape.path(ids[sequence % ids.len()], sequence)),
            );
        }

        let missing = |sequence: usize| request(Method::GET, missing_path(size, sequence));
        let (parts, _) = send(&runtime, &router, missing(0));
        assert_eq!(parts.status, StatusCode::NOT_FOUND);
        bench_requests(
            &mut group,
            &runtime,
            BenchmarkId::new("not_found", size),
            &router,
            missing,
        );

        let wrong_method = |sequence: usize| {
            let id = sequence % size;
            request(Method::DELETE, Shape::ALL[id % Shape::ALL.len()].path(id, sequence))
        };
        let (parts, _) = send(&runtime, &router, wrong_method(0));
        assert_eq!(parts.status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(parts.headers[header::ALLOW], "GET,HEAD");
        bench_requests(
            &mut group,
            &runtime,
            BenchmarkId::new("method_not_allowed", size),
            &router,
            wrong_method,
        );
    }

    group.finish();
}
