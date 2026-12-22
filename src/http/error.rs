use thiserror::Error;
use wreq::StatusCode;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Client(#[from] ClientError),

    #[error(transparent)]
    Request(#[from] RequestError),
}

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("golden_key is missing or empty")]
    MissingGK,

    #[error("failed to parse URL: {0}")]
    FailedParseUrl(#[source] url::ParseError),

    #[error("unsupported base URL scheme `{0}` (expected http or https)")]
    UnsupportedScheme(String),

    #[error("base URL has no host")]
    MissingHost,

    #[error("invalid proxy: {0}")]
    InvalidProxy(#[source] wreq::Error),

    #[error("failed to build HTTP client: {0}")]
    FailedBuildClient(#[source] wreq::Error),
}

#[derive(Debug, Error)]
pub enum RequestError {
    #[error("HTTP client error: {0}")]
    Client(StatusCode),

    #[error("HTTP server error: {0}")]
    Server(StatusCode),

    #[error("unexpected HTTP status: {0}")]
    Unexpected(StatusCode),

    #[error("request failed: {0}")]
    Transport(#[source] wreq::Error),

    #[error("failed to build endpoint URL: {0}")]
    FailedBuildEndpoint(#[source] url::ParseError),

    #[error("unexpected origin: expected {expected}, got {actual}")]
    UnexpectedOrigin { expected: String, actual: String },

    #[error("failed to read response body: {0}")]
    FailedGetText(#[source] wreq::Error),
}

impl From<StatusCode> for RequestError {
    fn from(status: StatusCode) -> Self {
        if status.is_server_error() {
            Self::Server(status)
        } else if status.is_client_error() {
            Self::Client(status)
        } else {
            Self::Unexpected(status)
        }
    }
}
