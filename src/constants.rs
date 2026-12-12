use std::time::Duration;

pub(crate) const DEFAULT_MAX_CONNECTIONS: u32 = 10;
pub(crate) const DEFAULT_CODE_LENGTH: usize = 7;
pub(crate) const DEFAULT_CODE_INSERT_ATTEMPTS: u32 = 5;
pub(crate) const DEFAULT_TOKEN_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);
pub(crate) const MIN_CODE_LENGTH: usize = 4;
pub(crate) const MAX_CODE_LENGTH: usize = 32;

pub(crate) const BASE62: &[u8; 62] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
pub(crate) const UNBIASED_BYTE_LIMIT: u8 = 248;
pub(crate) const RANDOM_BATCH_BYTES: usize = 64;
pub(crate) const EVENT_ID_BYTES: usize = 16;
pub(crate) const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

pub(crate) const CUSTOM_EVENT_PREFIX: &str = "custom:";
pub(crate) const CUSTOM_EVENT_NAME_MAX_BYTES: usize = 64;

pub(crate) const MAX_FIELD_BYTES: usize = 256;
pub(crate) const MAX_META_BYTES: usize = 4096;
pub(crate) const EMPTY_META: &str = "{}";
