use crate::constants::{
    BASE62, EVENT_ID_BYTES, HEX_DIGITS, RANDOM_BATCH_BYTES, UNBIASED_BYTE_LIMIT,
};
use crate::error::{Result, TrackError};

pub(crate) fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| TrackError::Entropy)?;
    Ok(bytes)
}

pub(crate) fn short_code(length: usize) -> Result<String> {
    let mut code = String::with_capacity(length);
    while code.len() < length {
        let batch: [u8; RANDOM_BATCH_BYTES] = random_bytes()?;
        let accepted = batch
            .into_iter()
            .filter(|byte| *byte < UNBIASED_BYTE_LIMIT)
            .map(|byte| char::from(BASE62[usize::from(byte) % BASE62.len()]));
        for symbol in accepted.take(length - code.len()) {
            code.push(symbol);
        }
    }
    Ok(code)
}

pub(crate) fn event_id() -> Result<String> {
    let bytes: [u8; EVENT_ID_BYTES] = random_bytes()?;
    Ok(to_hex(&bytes))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .flat_map(|byte| {
            [
                HEX_DIGITS[usize::from(byte >> 4)],
                HEX_DIGITS[usize::from(byte & 0x0f)],
            ]
        })
        .map(char::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn unbiased_limit_is_a_multiple_of_the_alphabet() {
        assert_eq!(usize::from(UNBIASED_BYTE_LIMIT) % BASE62.len(), 0);
        assert!(usize::from(UNBIASED_BYTE_LIMIT) + BASE62.len() > 256);
    }

    #[test]
    fn short_code_has_requested_length_and_alphabet() {
        for length in [4, 7, 32, 100] {
            let code = short_code(length).unwrap();
            assert_eq!(code.len(), length);
            assert!(code.bytes().all(|b| b.is_ascii_alphanumeric()));
        }
    }

    #[test]
    fn short_codes_do_not_repeat() {
        let codes: HashSet<String> = (0..1000).map(|_| short_code(7).unwrap()).collect();
        assert_eq!(codes.len(), 1000);
    }

    #[test]
    fn event_id_is_32_hex_chars() {
        let id = event_id().unwrap();
        assert_eq!(id.len(), 32);
        assert!(id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_ne!(id, event_id().unwrap());
    }

    #[test]
    fn to_hex_encodes_each_nibble() {
        assert_eq!(to_hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
    }
}
