//! The glue between the interface and the core, as each language package has its own: the
//! fallback's settings in their canonical JSON names, and the conversion every entry point runs.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock, PoisonError};

use html_to_markdown_converter::fetch::__private::{self as surface, Names};
use html_to_markdown_converter::fetch::{ApiKey, Client, Error, FetchOptions, JsRender};
use html_to_markdown_converter::{Conversion, MAX_INPUT_BYTES_LIMIT, Options};
use serde::Deserialize;
use serde_json::value::RawValue;

/// How messages name the refetch switch and the URL option when the caller does not say.
const NAMES: Names = Names {
    switch: "refetch",
    url: "url",
};

/// What a name a caller gives may be.
const NAME_ACCEPTED: &str = "1 to 64 bytes without control characters";

/// How many different names one process may give. Each is kept for the life of the process, as
/// the core takes names that live as long; a package gives the same two on every call.
const MAX_NAMES: usize = 64;

/// The HTML a conversion starts from.
pub(crate) enum Input<'a> {
    /// HTML as text.
    Text(Cow<'a, str>),
    /// HTML as bytes, whose encoding is detected.
    Bytes(&'a [u8]),
}

/// The fallback's settings, in their canonical JSON names.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fallback {
    #[serde(default)]
    refetch: bool,
    #[serde(default)]
    js_render: Option<bool>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    max_requests: Option<u32>,
    #[serde(default)]
    names: Option<GivenNames>,
    /// `names`, kept once the settings are read in full.
    #[serde(skip)]
    kept: Option<Names>,
}

/// How the caller's messages name its refetch switch and its URL option, as `names`:
/// `{"switch": …, "url": …}`, each checked.
#[derive(Debug)]
struct GivenNames {
    switch: String,
    url: String,
}

impl<'de> Deserialize<'de> for GivenNames {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<GivenNames, D::Error> {
        use serde::de::{self, MapAccess, Visitor};

        /// Reads a JSON object only (rejecting arrays) without buffering arbitrary `Value` trees.
        struct NamesVisitor;

        impl<'de> Visitor<'de> for NamesVisitor {
            type Value = GivenNames;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a map")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<GivenNames, A::Error> {
                const FIELDS: &[&str] = &["switch", "url"];
                let mut switch: Option<String> = None;
                let mut url: Option<String> = None;
                while let Some(key) = map.next_key::<Cow<'de, str>>()? {
                    match key.as_ref() {
                        "switch" => {
                            if switch.is_some() {
                                return Err(de::Error::duplicate_field("switch"));
                            }
                            switch = Some(map.next_value()?);
                        }
                        "url" => {
                            if url.is_some() {
                                return Err(de::Error::duplicate_field("url"));
                            }
                            url = Some(map.next_value()?);
                        }
                        other => return Err(de::Error::unknown_field(other, FIELDS)),
                    }
                }
                let switch = switch.ok_or_else(|| de::Error::missing_field("switch"))?;
                let url = url.ok_or_else(|| de::Error::missing_field("url"))?;
                let checked = |option: &'static str, name: String| {
                    if (1..=64).contains(&name.len()) && !name.chars().any(char::is_control) {
                        Ok(name)
                    } else {
                        Err(de::Error::custom(invalid_name(option, name, NAME_ACCEPTED)))
                    }
                };
                Ok(GivenNames {
                    switch: checked("names.switch", switch)?,
                    url: checked("names.url", url)?,
                })
            }
        }

        deserializer.deserialize_map(NamesVisitor)
    }
}

/// The message for a name that cannot be taken.
fn invalid_name(option: &'static str, value: String, accepted: &'static str) -> String {
    Error::InvalidOption {
        option,
        value,
        accepted,
    }
    .to_string()
}

/// `given`, kept for the life of the process, both or neither; the same text is kept once.
fn kept(given: &GivenNames) -> Result<Names, String> {
    static KEPT: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut kept = KEPT
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let mut new: Vec<(&'static str, &String)> =
        [("names.switch", &given.switch), ("names.url", &given.url)]
            .into_iter()
            .filter(|(_, name)| !kept.contains(name.as_str()))
            .collect();
    // The same new text given for both takes one place.
    new.dedup_by(|(_, second), (_, first)| second == first);
    let room = MAX_NAMES.saturating_sub(kept.len());
    if let Some(&(option, name)) = new.get(room) {
        return Err(invalid_name(
            option,
            name.clone(),
            "one of at most 64 different names in a process",
        ));
    }
    let mut keep = |name: &String| match kept.get(name.as_str()) {
        Some(&name) => name,
        None => {
            let name: &'static str = Box::leak(name.clone().into_boxed_str());
            kept.insert(name);
            name
        }
    };
    Ok(Names {
        switch: keep(&given.switch),
        url: keep(&given.url),
    })
}

impl Fallback {
    pub(crate) fn refetch(&self) -> bool {
        self.refetch
    }

    fn fetch_options(&self) -> FetchOptions {
        let mut fetch = FetchOptions::new();
        if let Some(on) = self.js_render {
            fetch = fetch.with_js_render(JsRender::from(on));
        }
        if let Some(code) = &self.location {
            fetch = fetch.with_location(code.clone());
        }
        if let Some(requests) = self.max_requests {
            fetch = fetch.with_max_requests(requests);
        }
        fetch
    }

    fn names(&self) -> Names {
        self.kept.unwrap_or(NAMES)
    }
}

/// The options and the fallback's settings, each a JSON object of canonical names.
///
/// # Errors
///
/// The message of an `invalid_option` error, for the options first.
pub(crate) fn settings(options: &str, fallback: &str) -> Result<(Options, Fallback), String> {
    let options = parsed(options, "options", &OPTIONS_ACCEPTED)?;
    let mut fallback: Fallback = parsed(fallback, "fallback options", &FALLBACK_ACCEPTED)?;
    if let Some(given) = &fallback.names {
        let names =
            kept(given).map_err(|message| format!("invalid fallback options: {message}"))?;
        fallback.kept = Some(names);
    }
    Ok((options, fallback))
}

/// What each option accepts, in the core's words, for a value that its type cannot hold (a
/// negative or fractional number, or a value of another type); the core checks the rest.
pub(crate) const OPTIONS_ACCEPTED: [(&str, &str); 10] = [
    ("mode", "llm or full"),
    ("url", "an absolute http or https URL"),
    (
        "charset",
        "a WHATWG encoding label, such as utf-8 or windows-1252",
    ),
    ("http_status", "an HTTP status code from 100 to 599"),
    ("max_input_bytes", "an integer from 1 to 1073741824"),
    ("max_depth", "an integer from 1 to 1024"),
    ("links", "keep, clean or text"),
    ("images", "keep, with_alt, alt or drop"),
    ("metadata_header", "true or false"),
    ("max_tokens", "an integer of at least 1"),
];

/// [`OPTIONS_ACCEPTED`] for the fallback's settings.
pub(crate) const FALLBACK_ACCEPTED: [(&str, &str); 4] = [
    ("refetch", "true or false"),
    ("js_render", "true or false"),
    ("location", "a two-letter country code such as DE"),
    ("max_requests", "a number of requests from 1 to 3"),
];

/// The most characters of a wrong value a message shows.
const SHOWN_CHARS: usize = 64;

/// `json` read as `T`. When it cannot be, the message names the first option of `accepted`
/// whose value `T` cannot take, and what it accepts; otherwise it is serde's, after `what`.
fn parsed<T: serde::de::DeserializeOwned>(
    json: &str,
    what: &str,
    accepted: &[(&str, &str)],
) -> Result<T, String> {
    // Serde would also read an array, as the fields in their order.
    if !json.trim_start().starts_with('{') {
        return Err(format!("invalid {what}: expected a JSON object"));
    }
    serde_json::from_str(json).map_err(|error| {
        refused::<T>(json, accepted).unwrap_or_else(|| format!("invalid {what}: {error}"))
    })
}

/// The message for the first option of `accepted` that `T` cannot take alone, if any.
fn refused<T: serde::de::DeserializeOwned>(
    json: &str,
    accepted: &[(&str, &str)],
) -> Option<String> {
    let members: HashMap<String, Box<RawValue>> = serde_json::from_str(json).ok()?;
    accepted.iter().find_map(|&(name, accepted)| {
        let value = members.get(name)?;
        let alone = format!("{{\"{name}\":{}}}", value.get());
        if serde_json::from_str::<T>(&alone).is_ok() {
            return None;
        }
        // A URL is not shown: it may hold a user name and password.
        if name == "url" {
            return Some(format!("invalid {name}: expected {accepted}"));
        }
        // A string as its text, anything else as its JSON.
        let text =
            serde_json::from_str::<String>(value.get()).unwrap_or_else(|_| value.get().to_owned());
        let mut shown: String = text.chars().take(SHOWN_CHARS).collect();
        if shown.len() < text.len() {
            shown.push('…');
        }
        Some(format!("invalid {name} {shown:?}: expected {accepted}"))
    })
}

/// The fetch options' error, if any; checked before the input, refetching or not.
///
/// # Errors
///
/// `invalid_option` for a fetch option out of range.
pub(crate) fn check(fallback: &Fallback) -> Result<(), Error> {
    surface::check(&fallback.fetch_options())
}

/// Converts `input`, whose fetch options are [`check`]ed and whose size is within the limit
/// as given (before any invalid byte became the three bytes of U+FFFD). Without `refetch`
/// the result is the core's, as in every language; with it, a page that is not its content is
/// fetched again through the client of `key` or the environment.
///
/// # Errors
///
/// `invalid_option` for the fetch options or the key, the conversion's errors, and those of
/// the environment's settings.
pub(crate) fn convert(
    input: &Input<'_>,
    options: &Options,
    fallback: &Fallback,
    key: Option<&str>,
) -> Result<Conversion, Error> {
    let fetch = fallback.fetch_options();
    let conversion = match input {
        // U+FFFD made the text longer than the bytes given: the core takes it at its new length.
        Input::Text(text)
            if options.max_input_bytes() > 0 && text.len() as u64 > options.max_input_bytes() =>
        {
            let length = (text.len() as u64).min(MAX_INPUT_BYTES_LIMIT);
            let options = options.clone().with_max_input_bytes(length);
            html_to_markdown_converter::convert(text, &options)
        }
        Input::Text(text) => html_to_markdown_converter::convert(text, options),
        Input::Bytes(bytes) => html_to_markdown_converter::convert_bytes(bytes, options),
    }?;
    if !fallback.refetch {
        return Ok(conversion);
    }
    // Only a page that is not its content needs the client (and the environment read).
    let client = if conversion.signals().refetch() {
        client(key)?
    } else {
        None
    };
    surface::refetch(
        conversion,
        options,
        client.as_ref(),
        &fetch,
        fallback.names(),
    )
}

/// Fetches `url` through the Oxylabs Web API and converts it. A URL that is not UTF-8 is
/// refused before anything else.
///
/// # Errors
///
/// `invalid_url` for a URL that is not UTF-8, else as the core's `convert_url`, with
/// `fallback_not_configured` when no key is set.
pub(crate) fn convert_url(
    url: &[u8],
    options: &Options,
    fallback: &Fallback,
    key: Option<&str>,
) -> Result<Conversion, Error> {
    let Ok(url) = std::str::from_utf8(url) else {
        return Err(not_utf8(url));
    };
    surface::convert_url(
        url,
        options,
        client(key)?.as_ref(),
        &fallback.fetch_options(),
    )
}

/// The client of `key`, or of the environment's key; `None` when no key is set.
fn client(key: Option<&str>) -> Result<Option<Client>, Error> {
    surface::reused_client(key.map(ApiKey::new).transpose()?)
}

/// The `invalid_url` error for a URL that is not UTF-8, shown as the core shows a refused URL:
/// U+FFFD for each invalid sequence, without a user name or password, cut after 80 characters.
fn not_utf8(url: &[u8]) -> Error {
    let url = without_credentials(&String::from_utf8_lossy(url));
    let url = if url.chars().count() > 80 {
        format!("{}…", url.chars().take(80).collect::<String>())
    } else {
        url
    };
    Error::InvalidUrl {
        url,
        reason: "it is not valid UTF-8",
    }
}

/// `url` with everything between its scheme's `://` (or its start) and its last `@` hidden:
/// a password may hold `/`, `?`, `#` or `://`, and a mistyped scheme hides where the authority
/// starts. Only a valid RFC 3986 scheme before `://` is kept.
fn without_credentials(url: &str) -> String {
    let Some((before, host)) = url.rsplit_once('@') else {
        return url.to_owned();
    };
    let scheme = before
        .split_once("://")
        .filter(|(scheme, _)| is_scheme(scheme))
        .map_or_else(String::new, |(scheme, _)| format!("{scheme}://"));
    format!("{scheme}***@{host}")
}

/// Whether `text` has RFC 3986 scheme syntax (`ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )`).
fn is_scheme(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes.next().is_some_and(|byte| byte.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}
