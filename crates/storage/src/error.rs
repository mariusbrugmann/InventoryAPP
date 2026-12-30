use inv_core::{ApiError, ErrorKind};
use rusqlite::ErrorCode;

/// Internal error: lets `?` work on SQLite and JSON errors inside a transaction.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        let message = match &e {
            Error::Api(api) => return api.clone(),
            Error::Sql(sql) => match sql.sqlite_error_code() {
                Some(ErrorCode::DiskFull) => {
                    "The disk is full, so nothing was saved. Free up some space and try again.".into()
                }
                Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => {
                    "Another program is using the store's file. Close it and try again.".into()
                }
                Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => {
                    "The store's file is damaged. Restore your latest backup.".into()
                }
                Some(ErrorCode::CannotOpen | ErrorCode::ReadOnly | ErrorCode::PermissionDenied) => {
                    "The store's file could not be opened for writing. Check that you have access to its folder.".into()
                }
                _ => format!("The store's data could not be read or saved. Details: {sql}"),
            },
            Error::Json(json) => format!("Some of the store's data could not be read. Details: {json}"),
        };
        ApiError::new(ErrorKind::Internal, message)
    }
}
