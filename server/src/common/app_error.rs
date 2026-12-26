use std::{
    fmt::Display, num::ParseIntError, str::ParseBoolError, string::FromUtf8Error,
    time::SystemTimeError,
};

#[derive(Debug)]
pub enum AppError {
    SystemError(String),
    NotFound(String),
    BadRequest(String),
}

impl Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::SystemError(msg) => write!(f, "System error: {}", msg),
            AppError::BadRequest(msg) => write!(f, "Bad request: {}", msg),
            AppError::NotFound(msg) => write!(f, "Error: {}", msg),
        }
    }
}

impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        // `reqwest::Error::to_string()` prints only the kind (e.g. "builder error")
        // and hides the real cause in `source()`. Flatten the chain so the logged
        // message in `into_response` is actionable.
        Self::SystemError(error_chain_with_sources(&value))
    }
}

/// Renders `err` plus every entry of its `source()` chain, joined with ": ".
///
/// Takes a `dyn std::error::Error` instead of a generic bound because
/// `anyhow::Error` does not implement `std::error::Error`; callers deref it
/// (`&*value`), while concrete types coerce via `&value`.
fn error_chain_with_sources(err: &(dyn std::error::Error + '_)) -> String {
    let mut msg = err.to_string();
    let mut source = err.source();
    while let Some(cause) = source {
        msg.push_str(": ");
        msg.push_str(&cause.to_string());
        source = cause.source();
    }
    msg
}

impl From<ParseIntError> for AppError {
    fn from(value: ParseIntError) -> Self {
        Self::BadRequest(value.to_string())
    }
}

impl From<ParseBoolError> for AppError {
    fn from(value: ParseBoolError) -> Self {
        Self::BadRequest(value.to_string())
    }
}

impl From<anyhow::Error> for AppError {
    fn from(value: anyhow::Error) -> Self {
        // `anyhow::Error` does not implement `std::error::Error`, so deref it to
        // the underlying `dyn StdError` to flatten the source chain.
        Self::SystemError(error_chain_with_sources(&*value))
    }
}

impl From<http::Error> for AppError {
    fn from(value: http::Error) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<InvalidHeaderValue> for AppError {
    fn from(value: InvalidHeaderValue) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<InvalidMethod> for AppError {
    fn from(value: InvalidMethod) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<InvalidHeaderName> for AppError {
    fn from(value: InvalidHeaderName) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<url::ParseError> for AppError {
    fn from(value: url::ParseError) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<axum::Error> for AppError {
    fn from(value: axum::Error) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<ToStrError> for AppError {
    fn from(value: ToStrError) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<ImageError> for AppError {
    fn from(value: ImageError) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        Self::SystemError(error_chain_with_sources(&value))
    }
}

#[cfg(feature = "db")]
impl From<sqlx::Error> for AppError {
    fn from(value: sqlx::Error) -> Self {
        Self::SystemError(error_chain_with_sources(&value))
    }
}

impl From<FromUtf8Error> for AppError {
    fn from(value: FromUtf8Error) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        Self::SystemError(value.to_string())
    }
}

impl From<SystemTimeError> for AppError {
    fn from(value: SystemTimeError) -> Self {
        Self::SystemError(value.to_string())
    }
}

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use http::{
    header::{InvalidHeaderName, InvalidHeaderValue, ToStrError},
    method::InvalidMethod,
};
use image::ImageError;

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, error_message) = match self {
            AppError::SystemError(msg) => {
                tracing::error!("System error: {}", msg);
                (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error".to_string())
            }
            AppError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            AppError::NotFound(msg) => (StatusCode::NOT_FOUND, msg),
        };

        (status, error_message).into_response()
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fmt;

    #[derive(Debug)]
    struct Root;
    impl fmt::Display for Root {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "root cause")
        }
    }
    impl Error for Root {}

    #[derive(Debug)]
    struct Mid(Root);
    impl fmt::Display for Mid {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "mid error")
        }
    }
    impl Error for Mid {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn flattens_the_whole_source_chain() {
        assert_eq!(super::error_chain_with_sources(&Mid(Root)), "mid error: root cause");
    }

    #[test]
    fn no_source_yields_just_the_message() {
        assert_eq!(super::error_chain_with_sources(&Root), "root cause");
    }
}
