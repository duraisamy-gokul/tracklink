use std::fmt;
use std::time::Duration;

use crate::constants::{
    DEFAULT_CODE_INSERT_ATTEMPTS, DEFAULT_CODE_LENGTH, DEFAULT_MAX_CONNECTIONS, DEFAULT_TOKEN_TTL,
    MAX_CODE_LENGTH, MIN_CODE_LENGTH,
};
use crate::error::{Result, TrackError};

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub max_connections: u32,
    pub code_length: usize,
    pub code_insert_attempts: u32,
    pub token_ttl: Option<Duration>,
}

impl Config {
    pub fn new(database_url: impl Into<String>) -> Self {
        Self {
            database_url: database_url.into(),
            max_connections: DEFAULT_MAX_CONNECTIONS,
            code_length: DEFAULT_CODE_LENGTH,
            code_insert_attempts: DEFAULT_CODE_INSERT_ATTEMPTS,
            token_ttl: Some(DEFAULT_TOKEN_TTL),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.database_url.trim().is_empty() {
            return Err(TrackError::InvalidInput("database_url"));
        }
        if self.max_connections == 0 {
            return Err(TrackError::InvalidInput("max_connections"));
        }
        if !(MIN_CODE_LENGTH..=MAX_CODE_LENGTH).contains(&self.code_length) {
            return Err(TrackError::InvalidInput("code_length"));
        }
        if self.code_insert_attempts == 0 {
            return Err(TrackError::InvalidInput("code_insert_attempts"));
        }
        Ok(())
    }

    pub(crate) fn is_in_memory(&self) -> bool {
        self.database_url.contains(":memory:") || self.database_url.contains("mode=memory")
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("database_url", &"<redacted>")
            .field("max_connections", &self.max_connections)
            .field("code_length", &self.code_length)
            .field("code_insert_attempts", &self.code_insert_attempts)
            .field("token_ttl", &self.token_ttl)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_applies_documented_defaults() {
        let config = Config::new("sqlite::memory:");
        assert_eq!(config.max_connections, 10);
        assert_eq!(config.code_length, 7);
        assert_eq!(config.code_insert_attempts, 5);
        assert_eq!(config.token_ttl, Some(Duration::from_secs(2_592_000)));
        assert!(config.validate().is_ok());
    }

    #[test]
    fn debug_redacts_database_url() {
        let config = Config::new("postgres://user:secret@localhost/db");
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("secret"));
        assert!(rendered.contains("<redacted>"));
    }

    type Mutation = fn(&mut Config);

    #[test]
    fn validate_rejects_out_of_range_values() {
        let cases: [(Mutation, &str); 4] = [
            (|c| c.database_url = " ".into(), "database_url"),
            (|c| c.max_connections = 0, "max_connections"),
            (|c| c.code_length = 3, "code_length"),
            (|c| c.code_insert_attempts = 0, "code_insert_attempts"),
        ];
        for (mutate, field) in cases {
            let mut config = Config::new("sqlite::memory:");
            mutate(&mut config);
            assert!(matches!(config.validate(), Err(TrackError::InvalidInput(f)) if f == field));
        }
    }

    #[test]
    fn detects_in_memory_urls() {
        assert!(Config::new("sqlite::memory:").is_in_memory());
        assert!(Config::new("sqlite:file:x?mode=memory&cache=shared").is_in_memory());
        assert!(!Config::new("sqlite://tracklink.db").is_in_memory());
    }
}
