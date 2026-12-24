use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Not found: {0} element")]
    MissingElement(&'static str),

    #[error("Nof found: {0} attribute")]
    MissingAttribute(&'static str),

    #[error("Not found: {0} text")]
    MissingText(&'static str),

    #[error("Failed parse json: {0}")]
    FailedParseJson(#[source] serde_json::Error),

    #[error("Failed parse number: {0}")]
    FailedParseNumber(#[source] std::num::ParseIntError),

    #[error("Invalid avatar style: {0}")]
    InvalidAvatarStyle(String),
}
