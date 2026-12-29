//! The bearer check in front of every route. It looks at headers only.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

use crate::Service;

/// The digest of the whole `Authorization` value that is accepted. Comparing digests keeps the
/// comparison constant in time also when the lengths differ.
pub struct Credential([u8; 32]);

impl Credential {
    #[must_use]
    pub fn new(token: &str) -> Self {
        Self(Sha256::digest(format!("Bearer {token}")).into())
    }

    #[must_use]
    pub fn accepts(&self, header: &[u8]) -> bool {
        let given: [u8; 32] = Sha256::digest(header).into();
        given.ct_eq(&self.0).into()
    }
}

/// Answers 401 with an empty body unless the request carries the credential. The request body is
/// not touched before that: `next` is the only thing that reads it.
pub async fn require_bearer(
    State(service): State<Arc<Service>>,
    request: Request,
    next: Next,
) -> Response {
    let accepted = request
        .headers()
        .get(header::AUTHORIZATION)
        .is_some_and(|value| service.credential.accepts(value.as_bytes()));
    if accepted {
        next.run(request).await
    } else {
        service
            .log
            .line(format_args!("refused: no or wrong credential"));
        StatusCode::UNAUTHORIZED.into_response()
    }
}
