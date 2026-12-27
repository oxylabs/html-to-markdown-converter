//! Ending a conversion early, at its caller's request.
//!
//! A conversion is checked for a request to stop between pieces of its input, between the
//! tokens the parser reads, and between its passes. The caller owns the flag and decides when to
//! set it, from another thread, so the conversion itself keeps no clock. The public functions
//! never stop: their stop is [`Never`], whose `Halt` is a type with no values, so they keep
//! their result types without unwrapping anything.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};

/// A conversion that was asked to stop and did, with no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stopped;

/// Whether a conversion should end early.
pub(crate) trait Stop: Copy {
    /// What a stopped conversion gives instead of its result.
    type Halt;

    /// `Err` once stopping was asked for.
    fn check(self) -> Result<(), Self::Halt>;

    /// The flag to watch while parsing, if any.
    fn flag(&self) -> Option<&AtomicBool>;
}

/// The stop of a conversion that always runs to its end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Never;

impl Stop for Never {
    type Halt = Infallible;

    fn check(self) -> Result<(), Infallible> {
        Ok(())
    }

    fn flag(&self) -> Option<&AtomicBool> {
        None
    }
}

impl Stop for &AtomicBool {
    type Halt = Stopped;

    fn check(self) -> Result<(), Stopped> {
        if self.load(Ordering::Relaxed) {
            Err(Stopped)
        } else {
            Ok(())
        }
    }

    fn flag(&self) -> Option<&AtomicBool> {
        Some(self)
    }
}

/// Whether `flag` asks to stop.
pub(crate) fn requested(flag: Option<&AtomicBool>) -> bool {
    flag.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::Stopped;
    use crate::{Mode, Options, convert, convert_bytes, convert_bytes_with, convert_with};

    /// Markup that html5ever's tree builder takes far longer than linear time on.
    fn slow_tree() -> String {
        "<h2><b><div><a>x".repeat(20_000)
    }

    /// One tag with many attributes, which html5ever's tokenizer checks against each other.
    fn slow_tag() -> String {
        let attrs: String = (0..60_000).map(|n| format!(" a{n}")).collect();
        format!("<p{attrs}>text</p>")
    }

    #[test]
    fn a_set_flag_stops_any_conversion_at_once() {
        let flag = AtomicBool::new(true);
        for html in ["", "<p>Hello</p>", "plain text", &slow_tree()] {
            for mode in [Mode::Llm, Mode::Full] {
                let options = Options::new().with_mode(mode);
                let start = Instant::now();
                assert_eq!(convert_with(html, &options, &flag).err(), Some(Stopped));
                assert_eq!(
                    convert_bytes_with(html.as_bytes(), &options, &flag).err(),
                    Some(Stopped)
                );
                assert!(
                    start.elapsed() < Duration::from_secs(1),
                    "{:?}",
                    start.elapsed()
                );
            }
        }
    }

    #[test]
    fn invalid_options_and_large_input_are_errors_before_any_stop() {
        let flag = AtomicBool::new(true);
        let options = Options::new().with_max_input_bytes(4);
        let result = convert_with("<p>Hello</p>", &options, &flag);
        assert!(matches!(
            result,
            Ok(Err(crate::Error::InputTooLarge { .. }))
        ));
    }

    #[test]
    fn an_unset_flag_changes_nothing() {
        let flag = AtomicBool::new(false);
        let pages = [
            "<title>T</title><nav><a href=/a>A</a></nav><main><h1>Head</h1><p>Some text of the page, long enough to be its content.</p></main>",
            "<meta charset=windows-1252><p>caf\u{e9}</p>",
            "<title>Just a moment...</title>",
            "",
        ];
        for html in pages {
            for mode in [Mode::Llm, Mode::Full] {
                let options = Options::new()
                    .with_mode(mode)
                    .with_url("https://example.com/");
                assert_eq!(
                    convert_with(html, &options, &flag),
                    Ok(convert(html, &options))
                );
                assert_eq!(
                    convert_bytes_with(html.as_bytes(), &options, &flag),
                    Ok(convert_bytes(html.as_bytes(), &options))
                );
            }
        }
    }

    #[test]
    fn a_slow_page_ends_soon_after_the_flag_is_set() {
        for html in [slow_tree(), slow_tag()] {
            let flag = Arc::new(AtomicBool::new(false));
            let setter = {
                let flag = Arc::clone(&flag);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    flag.store(true, Ordering::Relaxed);
                })
            };
            let start = Instant::now();
            let result = convert_with(&html, &Options::new(), &*flag);
            let took = start.elapsed();
            setter.join().unwrap();
            assert_eq!(
                result.err(),
                Some(Stopped),
                "{:.40}: ended before the stop",
                html
            );
            assert!(took < Duration::from_secs(3), "{:.40}: {took:?}", html);
        }
    }
}
