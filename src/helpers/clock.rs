use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(crate) fn now_millis() -> i64 {
    to_millis(SystemTime::now())
}

pub(crate) fn to_millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub(crate) fn from_millis(millis: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(millis).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn millis_round_trip() {
        let millis = 1_765_500_000_123;
        assert_eq!(to_millis(from_millis(millis)), millis);
    }

    #[test]
    fn pre_epoch_values_clamp_to_epoch() {
        assert_eq!(from_millis(-5), UNIX_EPOCH);
        assert_eq!(to_millis(UNIX_EPOCH - Duration::from_secs(1)), 0);
    }

    #[test]
    fn now_is_after_2025() {
        assert!(now_millis() > 1_735_689_600_000);
    }
}
