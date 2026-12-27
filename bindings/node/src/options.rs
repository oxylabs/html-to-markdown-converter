//! The options. The option structs describe them for the TypeScript declarations; the values
//! are read from the JavaScript object field by field, so unknown names and wrong types are
//! `invalid_option` errors.

use html_to_markdown_converter as converter;
use napi::bindgen_prelude::{FromNapiValue, JsObjectValue, Object};
use napi_derive::napi;
use serde_json::{Map, Value};

use crate::error::Failure;

/// The options of a conversion. An option left out takes the mode's default.
#[napi(object)]
pub struct Options {
    /// `'llm'` (the default) keeps the main content; `'full'` converts the whole page.
    #[napi(ts_type = "'llm' | 'full' | null")]
    pub mode: Option<String>,
    /// The page's absolute http(s) URL: makes relative links absolute.
    #[napi(ts_type = "string | null")]
    pub url: Option<String>,
    /// The encoding of `Uint8Array` input, a label such as `'windows-1251'`; it wins over the
    /// page's own declaration.
    #[napi(ts_type = "string | null")]
    pub charset: Option<String>,
    /// The HTTP status you got when fetching the page (100–599): helps spot block and error
    /// pages.
    #[napi(ts_type = "number | null")]
    pub http_status: Option<f64>,
    /// Links: keep them, clean them of tracking parameters and in-page links (the llm default),
    /// or keep only their text.
    #[napi(ts_type = "'keep' | 'clean' | 'text' | null")]
    pub links: Option<String>,
    /// Images: keep them, keep those with alt text, write only their alt text (the llm
    /// default), or drop them.
    #[napi(ts_type = "'keep' | 'with_alt' | 'alt' | 'drop' | null")]
    pub images: Option<String>,
    /// Start with the title, description and URL as YAML front matter (the llm default).
    #[napi(ts_type = "boolean | null")]
    pub metadata_header: Option<bool>,
    /// The most tokens of llm output (at least 1), cut between blocks where possible; full output
    /// is never cut.
    #[napi(ts_type = "number | null")]
    pub max_tokens: Option<f64>,
    /// The largest input accepted, in bytes: at most 1 GiB, default 32 MiB. On 6,000 real test
    /// pages, a page of 256 KiB or more took at most 23 times its size in memory.
    #[napi(ts_type = "number | null")]
    pub max_input_bytes: Option<f64>,
    /// The deepest element nesting kept as structure: 1 to 1024, default 512. Deeper content is
    /// flattened.
    #[napi(ts_type = "number | null")]
    pub max_depth: Option<f64>,
}

/// The options of `convertAsync`: those of `convert`, and the fetch through the Oxylabs Web
/// API for pages that are not their content.
#[napi(object)]
pub struct FetchOptions {
    /// `'llm'` (the default) keeps the main content; `'full'` converts the whole page.
    #[napi(ts_type = "'llm' | 'full' | null")]
    pub mode: Option<String>,
    /// The page's absolute http(s) URL: makes relative links absolute, and is what `refetch`
    /// fetches.
    #[napi(ts_type = "string | null")]
    pub url: Option<String>,
    /// The encoding of `Uint8Array` input, a label such as `'windows-1251'`; it wins over the
    /// page's own declaration.
    #[napi(ts_type = "string | null")]
    pub charset: Option<String>,
    /// The HTTP status you got when fetching the page (100–599): helps spot block and error
    /// pages.
    #[napi(ts_type = "number | null")]
    pub http_status: Option<f64>,
    /// Links: keep them, clean them of tracking parameters and in-page links (the llm default),
    /// or keep only their text.
    #[napi(ts_type = "'keep' | 'clean' | 'text' | null")]
    pub links: Option<String>,
    /// Images: keep them, keep those with alt text, write only their alt text (the llm
    /// default), or drop them.
    #[napi(ts_type = "'keep' | 'with_alt' | 'alt' | 'drop' | null")]
    pub images: Option<String>,
    /// Start with the title, description and URL as YAML front matter (the llm default).
    #[napi(ts_type = "boolean | null")]
    pub metadata_header: Option<bool>,
    /// The most tokens of llm output (at least 1), cut between blocks where possible; full output
    /// is never cut.
    #[napi(ts_type = "number | null")]
    pub max_tokens: Option<f64>,
    /// The largest input accepted, in bytes: at most 1 GiB, default 32 MiB. On 6,000 real test
    /// pages, a page of 256 KiB or more took at most 23 times its size in memory.
    #[napi(ts_type = "number | null")]
    pub max_input_bytes: Option<f64>,
    /// The deepest element nesting kept as structure: 1 to 1024, default 512. Deeper content is
    /// flattened.
    #[napi(ts_type = "number | null")]
    pub max_depth: Option<f64>,
    /// When the HTML is empty, a JavaScript shell, or a verification, access-denied or
    /// rate-limit page, fetch `url` through the Oxylabs Web API instead (paid requests).
    #[napi(ts_type = "boolean | null")]
    pub refetch: Option<bool>,
    /// Render JavaScript on every request (by default: when the page needs it).
    #[napi(ts_type = "boolean | null")]
    pub js_render: Option<bool>,
    /// Fetch from this country: a two-letter code such as `'DE'`.
    #[napi(ts_type = "string | null")]
    pub location: Option<String>,
    /// The most paid requests for the page, repeats included (1–3, default 3).
    #[napi(ts_type = "number | null")]
    pub max_requests: Option<f64>,
    /// The Oxylabs Web API key; else `OXYLABS_WEB_API_KEY`, also read from a `.env` file in the
    /// current directory or the nearest parent directory that has one.
    #[napi(ts_type = "string | null")]
    pub oxylabs_api_key: Option<String>,
}

/// The options of `convertUrl`.
#[napi(object)]
pub struct UrlOptions {
    /// `'llm'` (the default) keeps the main content; `'full'` converts the whole page.
    #[napi(ts_type = "'llm' | 'full' | null")]
    pub mode: Option<String>,
    /// Links: keep them, clean them of tracking parameters and in-page links (the llm default),
    /// or keep only their text.
    #[napi(ts_type = "'keep' | 'clean' | 'text' | null")]
    pub links: Option<String>,
    /// Images: keep them, keep those with alt text, write only their alt text (the llm
    /// default), or drop them.
    #[napi(ts_type = "'keep' | 'with_alt' | 'alt' | 'drop' | null")]
    pub images: Option<String>,
    /// Start with the title, description and URL as YAML front matter (the llm default).
    #[napi(ts_type = "boolean | null")]
    pub metadata_header: Option<bool>,
    /// The most tokens of llm output (at least 1), cut between blocks where possible; full output
    /// is never cut.
    #[napi(ts_type = "number | null")]
    pub max_tokens: Option<f64>,
    /// The largest page accepted, in bytes: at most 1 GiB, default 32 MiB.
    #[napi(ts_type = "number | null")]
    pub max_input_bytes: Option<f64>,
    /// The deepest element nesting kept as structure: 1 to 1024, default 512. Deeper content is
    /// flattened.
    #[napi(ts_type = "number | null")]
    pub max_depth: Option<f64>,
    /// Render JavaScript on every request (by default: when the page needs it).
    #[napi(ts_type = "boolean | null")]
    pub js_render: Option<bool>,
    /// Fetch from this country: a two-letter code such as `'DE'`.
    #[napi(ts_type = "string | null")]
    pub location: Option<String>,
    /// The most paid requests for the page, repeats included (1–3, default 3).
    #[napi(ts_type = "number | null")]
    pub max_requests: Option<f64>,
    /// The Oxylabs Web API key; else `OXYLABS_WEB_API_KEY`, also read from a `.env` file in the
    /// current directory or the nearest parent directory that has one.
    #[napi(ts_type = "string | null")]
    pub oxylabs_api_key: Option<String>,
}

/// The options of `convert`, in their JavaScript names.
pub(crate) const CONVERT_OPTIONS: &[&str] = &[
    "mode",
    "url",
    "charset",
    "httpStatus",
    "links",
    "images",
    "metadataHeader",
    "maxTokens",
    "maxInputBytes",
    "maxDepth",
];

/// The options that fetch pages, which only the Promise functions take.
pub(crate) const FETCH_OPTIONS: &[&str] = &[
    "refetch",
    "jsRender",
    "location",
    "maxRequests",
    "oxylabsApiKey",
];

/// The options of `convertAsync`.
pub(crate) const ASYNC_OPTIONS: &[&str] = &[
    "mode",
    "url",
    "charset",
    "httpStatus",
    "links",
    "images",
    "metadataHeader",
    "maxTokens",
    "maxInputBytes",
    "maxDepth",
    "refetch",
    "jsRender",
    "location",
    "maxRequests",
    "oxylabsApiKey",
];

/// The options of `convertUrl`.
pub(crate) const URL_OPTIONS: &[&str] = &[
    "mode",
    "links",
    "images",
    "metadataHeader",
    "maxTokens",
    "maxInputBytes",
    "maxDepth",
    "jsRender",
    "location",
    "maxRequests",
    "oxylabsApiKey",
];

/// Canonical option names and their JavaScript spelling, for messages.
const JS_NAMES: &[(&str, &str)] = &[
    ("http_status", "httpStatus"),
    ("metadata_header", "metadataHeader"),
    ("max_tokens", "maxTokens"),
    ("max_input_bytes", "maxInputBytes"),
    ("max_depth", "maxDepth"),
    ("js_render", "jsRender"),
    ("max_requests", "maxRequests"),
    ("oxylabs_api_key", "oxylabsApiKey"),
];

/// The names of the options `object` holds itself: `Object::keys` lists inherited names too,
/// and only the caller's own options count.
fn own_names(object: &Object<'_>) -> Result<Vec<String>, Failure> {
    let mut names = Vec::new();
    for name in Object::keys(object).map_err(|error| Failure::invalid(error.reason))? {
        if object
            .has_own_property(&name)
            .map_err(|error| Failure::invalid(error.reason))?
        {
            names.push(name);
        }
    }
    Ok(names)
}

/// An error for the option `name` unless it is one of `allowed`, or a fetch option left unset
/// or `false` in a call that never fetches. An option's name in other languages (`max_tokens`)
/// is answered with its JavaScript name.
fn refuse_unknown(object: &Object<'_>, name: &str, allowed: &[&str]) -> Result<(), Failure> {
    if allowed.contains(&name) {
        return Ok(());
    }
    // Only `convert` lacks the fetch options; `convertUrl` always fetches.
    let offline = !allowed.contains(&"jsRender");
    // A fetch option left unset (`undefined`, `null`) or `false` asks for nothing.
    let unset = matches!(
        object.get::<Option<bool>>(name).map(Option::flatten),
        Ok(None | Some(false))
    );
    if offline && unset && FETCH_OPTIONS.contains(&name) {
        return Ok(());
    }
    Err(Failure::invalid(
        if offline && FETCH_OPTIONS.contains(&name) {
            format!(
                "{name} fetches pages through the Oxylabs Web API, which convert never does: use convertAsync"
            )
        } else if let Some((_, js)) = JS_NAMES
            .iter()
            .find(|(canonical, js)| *canonical == name && allowed.contains(js))
        {
            format!("unknown option {name:?} (did you mean {js:?}?)")
        } else {
            format!("unknown option {name:?}")
        },
    ))
}

/// The options of one call, whichever function took them.
#[derive(Default)]
pub(crate) struct Settings {
    canonical: Map<String, Value>,
    refetch: bool,
    js_render: Option<bool>,
    location: Option<String>,
    max_requests: Option<u32>,
    pub(crate) key: Option<String>,
}

impl Settings {
    /// Reads `object`, which may hold the options named in `allowed`.
    pub(crate) fn read(object: Option<&Object<'_>>, allowed: &[&str]) -> Result<Settings, Failure> {
        let mut settings = Settings::default();
        let Some(object) = object else {
            return Ok(settings);
        };
        for name in &own_names(object)? {
            refuse_unknown(object, name, allowed)?;
        }
        let mut read = Reader {
            object,
            allowed,
            settings: &mut settings,
        };
        read.text("mode", "mode")?;
        read.text("url", "url")?;
        read.text("charset", "charset")?;
        read.whole("httpStatus", "http_status")?;
        read.text("links", "links")?;
        read.text("images", "images")?;
        read.flag("metadataHeader", "metadata_header")?;
        read.whole("maxTokens", "max_tokens")?;
        read.whole("maxInputBytes", "max_input_bytes")?;
        read.whole("maxDepth", "max_depth")?;
        settings.refetch = field::<bool>(object, allowed, "refetch")?.unwrap_or(false);
        settings.js_render = field(object, allowed, "jsRender")?;
        settings.location = field(object, allowed, "location")?;
        settings.max_requests = field::<f64>(object, allowed, "maxRequests")?
            .map(|value| {
                whole_number(value)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| {
                        Failure::invalid(format!(
                            "invalid maxRequests {value}: expected a whole number from 1 to 3"
                        ))
                    })
            })
            .transpose()?;
        settings.key = field(object, allowed, "oxylabsApiKey")?;
        Ok(settings)
    }

    /// The conversion's options, checked as the core checks them.
    pub(crate) fn options(&self) -> Result<converter::Options, Failure> {
        serde_json::from_value(Value::Object(self.canonical.clone()))
            .map_err(|error| Failure::invalid(js_names(&format!("invalid options: {error}"))))
    }

    /// Whether the call asked for refetching (`refetch: true`).
    pub(crate) fn refetch(&self) -> bool {
        self.refetch
    }

    /// How the call fetches pages through the Oxylabs Web API.
    pub(crate) fn fetch_options(&self) -> converter::fetch::FetchOptions {
        let mut fetch = converter::fetch::FetchOptions::new();
        if let Some(on) = self.js_render {
            fetch = fetch.with_js_render(converter::fetch::JsRender::from(on));
        }
        if let Some(code) = &self.location {
            fetch = fetch.with_location(code.clone());
        }
        if let Some(requests) = self.max_requests {
            fetch = fetch.with_max_requests(requests);
        }
        fetch
    }
}

/// Copies the options of the conversion itself into their canonical form.
struct Reader<'a, 'env> {
    object: &'a Object<'env>,
    allowed: &'a [&'a str],
    settings: &'a mut Settings,
}

impl Reader<'_, '_> {
    pub(crate) fn text(&mut self, name: &str, canonical: &str) -> Result<(), Failure> {
        if let Some(value) = field::<String>(self.object, self.allowed, name)? {
            if let Some((_, words)) = CHOICES.iter().find(|(option, _)| *option == canonical)
                && !words.contains(&value.as_str())
            {
                let expected: Vec<String> = words.iter().map(|word| format!("'{word}'")).collect();
                return Err(Failure::invalid(format!(
                    "invalid {name} {value:?}: expected one of {}",
                    expected.join(", ")
                )));
            }
            self.settings
                .canonical
                .insert(canonical.to_owned(), Value::String(value));
        }
        Ok(())
    }

    fn flag(&mut self, name: &str, canonical: &str) -> Result<(), Failure> {
        if let Some(value) = field::<bool>(self.object, self.allowed, name)? {
            self.settings
                .canonical
                .insert(canonical.to_owned(), Value::Bool(value));
        }
        Ok(())
    }

    /// A whole number from 0; the core checks its range. A value of another kind is refused
    /// with the option's range, as the core words it.
    fn whole(&mut self, name: &str, canonical: &str) -> Result<(), Failure> {
        let expected = WHOLE_RANGES
            .iter()
            .find(|(option, _)| *option == canonical)
            .map_or("a whole number", |(_, range)| range);
        let value = field::<f64>(self.object, self.allowed, name)
            .map_err(|_| Failure::invalid(format!("invalid {name}: expected {expected}")))?;
        let Some(value) = value else {
            return Ok(());
        };
        let Some(number) = whole_number(value).map(Value::from) else {
            return Err(Failure::invalid(format!(
                "invalid {name} {value}: expected {expected}"
            )));
        };
        self.settings.canonical.insert(canonical.to_owned(), number);
        Ok(())
    }
}

/// The whole-number options and what each accepts, in the words of the core's messages.
const WHOLE_RANGES: [(&str, &str); 4] = [
    ("http_status", "an HTTP status code from 100 to 599"),
    ("max_tokens", "an integer of at least 1"),
    ("max_input_bytes", "an integer from 1 to 1073741824"),
    ("max_depth", "an integer from 1 to 1024"),
];

/// The words the options that take one may have.
const CHOICES: [(&str, &[&str]); 3] = [
    ("mode", &["llm", "full"]),
    ("links", &["keep", "clean", "text"]),
    ("images", &["keep", "with_alt", "alt", "drop"]),
];

/// What a value of type `T` is, in JavaScript words.
fn kind<T>() -> &'static str {
    let name = std::any::type_name::<T>();
    if name.ends_with("bool") {
        "true or false"
    } else if name.ends_with("f64") {
        "a number"
    } else {
        "a string"
    }
}

/// 2 to the power of 64: the whole numbers below it fit in 64 bits, as in every other language.
/// A number above `Number.MAX_SAFE_INTEGER` is taken as the value it holds.
const TWO_TO_THE_64: f64 = 18_446_744_073_709_551_616.0;

/// `value` as a whole number from 0, if it is one that fits in 64 bits.
fn whole_number(value: f64) -> Option<u64> {
    (value.is_finite() && value.fract() == 0.0 && (0.0..TWO_TO_THE_64).contains(&value))
        .then_some(value as u64)
}

/// The option `name` of `object`: `undefined` and `null` leave it unset, and so does a value
/// `object` only inherits (from `Object.prototype`, for example), which the caller never gave.
fn field<T: FromNapiValue>(
    object: &Object<'_>,
    allowed: &[&str],
    name: &str,
) -> Result<Option<T>, Failure> {
    if !allowed.contains(&name)
        || !object
            .has_own_property(name)
            .map_err(|error| Failure::invalid(error.reason))?
    {
        return Ok(None);
    }
    object
        .get::<Option<T>>(name)
        .map(Option::flatten)
        .map_err(|_| Failure::invalid(format!("invalid {name}: expected {}", kind::<T>())))
}

/// `message` with the options in their JavaScript names.
pub(crate) fn js_names(message: &str) -> String {
    let mut text = message.to_owned();
    for (canonical, js) in JS_NAMES {
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find(canonical) {
            let (before, after) = rest.split_at(at);
            let tail = after.get(canonical.len()..).unwrap_or_default();
            let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            out.push_str(before);
            let whole_word = !word(out.chars().next_back()) && !word(tail.chars().next());
            out.push_str(if whole_word { js } else { canonical });
            rest = tail;
        }
        out.push_str(rest);
        text = out;
    }
    text
}
