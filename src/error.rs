use thiserror::Error;

#[derive(Debug, Error)]
pub enum TrackError {
    #[error("link not found")]
    LinkNotFound,
    #[error("link is disabled")]
    LinkDisabled,
    #[error("invalid input: {0}")]
    InvalidInput(&'static str),
    #[error("could not allocate a unique short code")]
    CodeSpaceExhausted,
    #[error("operating system random number generator failed")]
    Entropy,
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("metadata error: {0}")]
    Meta(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, TrackError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_input_names_the_field_only() {
        let message = TrackError::InvalidInput("product").to_string();
        assert_eq!(message, "invalid input: product");
    }

    #[test]
    fn database_errors_convert() {
        let error: TrackError = sqlx::Error::RowNotFound.into();
        assert!(matches!(error, TrackError::Database(_)));
    }
}
