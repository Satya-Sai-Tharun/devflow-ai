//! A JSON body whose rejections use the shared error envelope.
use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Request};
use serde::de::DeserializeOwned;

use crate::error::ApiError;

pub struct JsonBody<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for JsonBody<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, ApiError> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(JsonRejection::MissingJsonContentType(_)) => Err(ApiError::MEDIA_TYPE),
            Err(JsonRejection::JsonDataError(_)) => Err(ApiError::invalid(
                "A field is missing, unknown or has the wrong type.",
            )),
            Err(JsonRejection::BytesRejection(_)) => Err(ApiError::TOO_LARGE),
            Err(_) => Err(ApiError::MALFORMED),
        }
    }
}
