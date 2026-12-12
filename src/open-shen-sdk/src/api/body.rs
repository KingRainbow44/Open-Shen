use axum::Json;
use axum::extract::{FromRequest, Request};
use serde::de::DeserializeOwned;

use crate::api::error::ApiError;

/// A JSON request body; a malformed one answers `bad_request` with serde's reason.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(ApiError::bad_request(rejection.body_text())),
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::http::header;
    use serde::Deserialize;

    use super::*;
    use crate::api::error::ErrorCode;

    #[derive(Debug, Deserialize)]
    struct Login {
        identifier: String,
    }

    fn request(text: &'static str) -> Request {
        Request::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(text.into())
            .unwrap()
    }

    #[tokio::test]
    async fn a_body_missing_a_field_answers_bad_request_with_the_reason() {
        let Err(refused) = Body::<Login>::from_request(request("{}"), &()).await else {
            panic!("a body without `identifier` was accepted");
        };
        assert_eq!(refused.code, ErrorCode::BadRequest);
        let reason = refused.details["reason"].as_str().unwrap();
        assert!(reason.contains("identifier"), "{reason}");

        let Body(login) = Body::<Login>::from_request(request(r#"{"identifier":"a"}"#), &())
            .await
            .unwrap();
        assert_eq!(login.identifier, "a");
    }
}
