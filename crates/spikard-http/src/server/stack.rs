//! Phase two of the router build: the endpoints of the route table inside one stack of layers.
//!
//! This is the only file that calls `.layer(`. A router that leaves it gets no more routes and no more layers.

use super::layers::LayerState;
use super::route_table::RouteTable;
use super::security_headers::SecurityHeaders;
use axum::Router as AxumRouter;
use axum::http::HeaderName;

/// What the stack needs besides the routes.
pub(crate) struct Stack {
    pub(crate) state: LayerState,
    /// From [`credential_headers`](crate::auth::credential_headers); marked as sensitive before anything logs them
    pub(crate) credential_headers: Vec<HeaderName>,
    pub(crate) security_headers: SecurityHeaders,
}

impl Stack {
    /// Turn the table into the router of the application.
    ///
    /// 1. Build the endpoint of each entry: a handler calls [`pipeline::serve`](super::pipeline::serve). Wrap it in
    ///    step 9 with the settings of its policy, except for an upgrade.
    /// 2. Register the endpoints and merge the attached routers without their fallbacks, in step 9 with the default
    ///    policy. Set the 404 and the 405 problem.
    /// 3. Apply, from the outside in: the security headers, the sensitive headers, step 1,
    ///    [`select_policy`](super::layers::select_policy), then steps 2 to 8.
    ///
    /// The security headers are outside step 1, so that the response for a panic has them too.
    pub(crate) fn assemble(self, table: RouteTable) -> AxumRouter {
        let _ = (self, table);
        todo!("phase two of the router build")
    }
}
