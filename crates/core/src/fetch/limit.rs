//! A limit on requests across a process, for long-running servers.

use std::collections::VecDeque;
use std::fmt;
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::fetch::Error;

/// At most so many requests to the Web API in a sliding window of time, across every clone of
/// a [`Client`](crate::fetch::Client): for example `100/1h`. Repeats of failed requests count
/// too.
///
/// ```
/// use html_to_markdown_converter::fetch::RateLimit;
///
/// let limit = RateLimit::parse("100/1h")?;
/// assert_eq!(limit.to_string(), "100/1h");
/// let same: RateLimit = "100/1h".parse()?;
/// assert_eq!(same.to_string(), "100/1h");
/// # Ok::<(), html_to_markdown_converter::fetch::Error>(())
/// ```
#[derive(Debug)]
pub struct RateLimit {
    count: usize,
    window: Duration,
    text: String,
    sent: Mutex<VecDeque<Instant>>,
}

impl RateLimit {
    /// Reads a limit written `<requests>/<number><unit>`, the unit `s`, `m` or `h`.
    ///
    /// # Errors
    ///
    /// `invalid_option` for anything else, or a count or window of zero.
    pub fn parse(text: &str) -> Result<RateLimit, Error> {
        let refuse = || {
            Error::invalid_option(
                "oxylabs_rate_limit",
                text,
                "requests per time, such as 100/1h (units s, m, h)",
            )
        };
        let (count, window) = text.trim().split_once('/').ok_or_else(refuse)?;
        let count: usize = count.trim().parse().map_err(|_| refuse())?;
        let window = window.trim();
        let unit = window.chars().last().ok_or_else(refuse)?;
        let seconds = match unit {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            _ => return Err(refuse()),
        };
        let number: u64 = window
            .strip_suffix(unit)
            .and_then(|n| n.parse().ok())
            .ok_or_else(refuse)?;
        if count == 0 || number == 0 {
            return Err(refuse());
        }
        Ok(RateLimit {
            count,
            window: Duration::from_secs(number.saturating_mul(seconds)),
            text: format!("{count}/{number}{unit}"),
            sent: Mutex::new(VecDeque::new()),
        })
    }

    /// Counts one request at `now`, if the limit allows it.
    pub(crate) fn take(&self, now: Instant) -> bool {
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        while sent
            .front()
            .is_some_and(|first| now.saturating_duration_since(*first) >= self.window)
        {
            sent.pop_front();
        }
        if sent.len() >= self.count {
            return false;
        }
        sent.push_back(now);
        true
    }
}

impl fmt::Display for RateLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl FromStr for RateLimit {
    type Err = Error;

    /// As [`RateLimit::parse`].
    fn from_str(text: &str) -> Result<RateLimit, Error> {
        RateLimit::parse(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_read_in_the_oxylabs_format() {
        let limit = RateLimit::parse(" 100/1h ").unwrap();
        assert_eq!(
            (limit.count, limit.window),
            (100, Duration::from_secs(3600))
        );
        assert_eq!(
            RateLimit::parse("5/30m").unwrap().window,
            Duration::from_secs(1800)
        );
        assert_eq!(RateLimit::parse("2/10s").unwrap().to_string(), "2/10s");
        for bad in [
            "", "100", "100/h", "100/1d", "0/1h", "10/0m", "x/1h", "-1/1h", "1/1.5h",
        ] {
            let error = RateLimit::parse(bad).unwrap_err();
            assert_eq!(error.code(), "invalid_option", "{bad}");
        }
    }

    #[test]
    fn requests_beyond_the_limit_wait_for_the_window_to_move_on() {
        let limit = RateLimit::parse("2/1m").unwrap();
        let start = Instant::now();
        assert!(limit.take(start));
        assert!(limit.take(start + Duration::from_secs(10)));
        assert!(!limit.take(start + Duration::from_secs(59)));
        // The first request leaves the window after a minute.
        assert!(limit.take(start + Duration::from_secs(60)));
        assert!(!limit.take(start + Duration::from_secs(65)));
        assert!(limit.take(start + Duration::from_secs(71)));
    }
}
