mod error;
mod selectors;
mod user;

pub(crate) use error::{Error, Result};
pub(crate) use user::{AppData, get_user, parse_app_data};
