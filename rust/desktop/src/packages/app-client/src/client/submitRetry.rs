pub const RETRY_DELAYS_MS: [u64; 2] = [500, 1500];

pub fn retry_delay_ms(attempt: usize) -> Option<u64> {
    RETRY_DELAYS_MS.get(attempt).copied()
}

/// `submitWithNetworkRetry`: retries only network errors, sleeping the
/// attempt's delay between tries, and rethrows anything else.
pub fn submit_with_network_retry<T>(
    mut send: impl FnMut() -> Result<T, SubmitError>,
    mut sleep: impl FnMut(u64),
) -> Result<T, SubmitError> {
    let mut attempt = 0usize;
    loop {
        match send() {
            Ok(value) => return Ok(value),
            Err(error) => {
                let Some(delay) = retry_delay_ms(attempt) else {
                    return Err(error);
                };
                if !error.is_network {
                    return Err(error);
                }
                sleep(delay);
                attempt += 1;
            }
        }
    }
}

/// The caught send error: network errors are retried, others are rethrown.
#[derive(Clone, Debug, PartialEq)]
pub struct SubmitError {
    pub is_network: bool,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn returns_two_retry_delays_then_none() {
        assert_eq!(RETRY_DELAYS_MS, [500, 1500]);
        assert_eq!(retry_delay_ms(0), Some(500));
        assert_eq!(retry_delay_ms(1), Some(1500));
        assert_eq!(retry_delay_ms(2), None);
    }

    fn network(message: &str) -> SubmitError {
        SubmitError { is_network: true, message: message.to_string() }
    }

    fn other(message: &str) -> SubmitError {
        SubmitError { is_network: false, message: message.to_string() }
    }

    #[core::prelude::v1::test]
    fn retries_network_errors_twice_then_gives_up() {
        let mut attempts = 0;
        let mut slept = Vec::new();
        let result: Result<u32, SubmitError> = submit_with_network_retry(
            || {
                attempts += 1;
                Err(network("offline"))
            },
            |delay| slept.push(delay),
        );
        assert_eq!(result, Err(network("offline")));
        assert_eq!(attempts, 3);
        assert_eq!(slept, vec![500, 1500]);
    }

    #[core::prelude::v1::test]
    fn succeeds_after_a_retry() {
        let mut attempts = 0;
        let mut slept = Vec::new();
        let result = submit_with_network_retry(
            || {
                attempts += 1;
                if attempts == 1 { Err(network("blip")) } else { Ok(7) }
            },
            |delay| slept.push(delay),
        );
        assert_eq!(result, Ok(7));
        assert_eq!(slept, vec![500]);
    }

    #[core::prelude::v1::test]
    fn non_network_errors_are_not_retried() {
        let mut attempts = 0;
        let mut slept = Vec::new();
        let result: Result<u32, SubmitError> = submit_with_network_retry(
            || {
                attempts += 1;
                Err(other("rejected"))
            },
            |delay| slept.push(delay),
        );
        assert_eq!(result, Err(other("rejected")));
        assert_eq!(attempts, 1);
        assert!(slept.is_empty());
    }
}