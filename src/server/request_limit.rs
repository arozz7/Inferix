//! How large a request body may be.

use axum::extract::DefaultBodyLimit;
use axum::Router;

/// axum's own limit is 2 MB, less than a long conversation with a few images.
const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

/// Let routes accept long conversations and images.
pub fn allow_large_requests<S: Clone + Send + Sync + 'static>(router: Router<S>) -> Router<S> {
    router.layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES))
}
