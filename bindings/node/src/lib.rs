//! The native addon of the Node.js package: the core's conversion and the Oxylabs Web API
//! fallback in Node's shape, and the `htm` command. `napi build` generates the TypeScript
//! declarations from these items; the loader, `index.js`, is written by hand.

use html_to_markdown_converter as converter;
use html_to_markdown_converter::fetch::__private::{self as surface, Names};
use html_to_markdown_converter::fetch::ApiKey;
use napi::bindgen_prelude::{AsyncTask, Either, Object, Uint8ArraySlice, Unknown};
use napi::{Env, JsValue, Task, ValueType};
use napi_derive::napi;

mod error;
mod options;
mod result;

pub use error::Failure;
use error::guarded;
use options::{ASYNC_OPTIONS, CONVERT_OPTIONS, Settings, URL_OPTIONS};
pub use options::{FetchOptions, Options, UrlOptions};
pub use result::{Conversion, Metadata, Reason, Signals, Source, Warning};

/// How the package's messages name its refetch switch and its URL option.
const NAMES: Names = Names {
    switch: "refetch: true",
    url: "url",
};

/// The HTML, copied out of JavaScript values so it can be converted on another thread.
enum Input {
    Text(String),
    Bytes(Vec<u8>),
}

impl Input {
    fn as_ref(&self) -> InputRef<'_> {
        match self {
            Input::Text(text) => InputRef::Text(text),
            Input::Bytes(bytes) => InputRef::Bytes(bytes),
        }
    }
}

/// Borrowed HTML for conversion without an extra copy.
enum InputRef<'a> {
    Text(&'a str),
    Bytes(&'a [u8]),
}

/// The options argument as JavaScript gave it: an object, or anything else (refused).
type OptionsArg<'a> = Option<Either<Object<'a>, Unknown<'a>>>;

fn invalid_html() -> Failure {
    Failure::argument("The \"html\" argument must be a string or a Uint8Array")
}

/// Borrows a JavaScript `Uint8Array` (or `Buffer`) as a byte slice. Only hold the returned slice
/// after any JavaScript callbacks (such as option getters) have finished, so nothing can detach
/// or mutate the backing buffer while Rust reads it.
fn borrow_uint8_array<'env>(value: Unknown<'env>) -> Option<Uint8ArraySlice<'env>> {
    if !value.is_typedarray().unwrap_or(false) {
        return None;
    }
    // SAFETY: `value` is a live `napi_value` in this call's `env`; `Uint8ArraySlice`'s
    // `FromNapiValue` checks `napi_typedarray_type == uint8_array` and handles zero length.
    unsafe { value.cast::<Uint8ArraySlice<'env>>().ok() }
}

/// Checks `html` before reading options, so a bad `html` argument is reported first.
fn html_kind(html: Unknown<'_>) -> Result<ValueType, Failure> {
    match html.get_type() {
        Ok(ValueType::String) => Ok(ValueType::String),
        Ok(ValueType::Object) if borrow_uint8_array(html).is_some() => Ok(ValueType::Object),
        _ => Err(invalid_html()),
    }
}

/// Extracts a verified JavaScript string after option getters have finished.
fn read_js_string(html: Unknown<'_>) -> Result<String, Failure> {
    // SAFETY: `html_kind` already verified `ValueType::String` for this live `napi_value`.
    unsafe { html.cast::<String>() }.map_err(|_| invalid_html())
}

/// The options object; `undefined` and `null` give the defaults, and anything that is not a
/// plain object (a number, a string, an array) is refused.
fn options_object<'a>(options: OptionsArg<'a>) -> Result<Option<Object<'a>>, Failure> {
    let refused = || Failure::argument("The \"options\" argument must be an object");
    match options {
        None => Ok(None),
        Some(Either::A(object)) if !object.is_array().unwrap_or(true) => Ok(Some(object)),
        Some(_) => Err(refused()),
    }
}

/// Converts, and with `refetch` runs the fallback. Without it, the result is the core's, as in
/// every language.
fn convert_input(
    input: InputRef<'_>,
    settings: &Settings,
) -> Result<converter::Conversion, Failure> {
    let options = settings.options()?;
    let fetch = settings.fetch_options();
    // Checked whether or not the call refetches, so a mistake shows at once.
    surface::check(&fetch).map_err(Failure::from)?;
    guarded(|| {
        let conversion = match input {
            InputRef::Text(text) => converter::convert(text, &options),
            InputRef::Bytes(bytes) => converter::convert_bytes(bytes, &options),
        }?;
        if !settings.refetch() {
            return Ok(conversion);
        }
        // Only a page that is not its content needs the client (and the environment read).
        let client = if conversion.signals().refetch() {
            surface::reused_client(settings.key.as_deref().map(ApiKey::new).transpose()?)?
        } else {
            None
        };
        Ok(surface::refetch(
            conversion,
            &options,
            client.as_ref(),
            &fetch,
            NAMES,
        )?)
    })
}

/// Converts HTML to Markdown, on this thread and never through the network. `html` is a
/// string, or bytes whose encoding is detected from the page (`charset` overrides it). Broken
/// HTML is never an error. Throws an `InvalidOptionError` (code `invalid_option`) or an
/// `InputTooLargeError` (code `input_too_large`), both `ConversionError`s, and a
/// `ConversionError` with the code `binary_input` for binary data, such as a page saved still
/// compressed, an image or a PDF.
#[napi(ts_args_type = "html: string | Uint8Array, options?: Options | null")]
pub fn convert(env: Env, html: Unknown<'_>, options: OptionsArg<'_>) -> napi::Result<Conversion> {
    let result = html_kind(html).and_then(|kind| {
        let options = options_object(options)?;
        let settings = Settings::read(options.as_ref(), CONVERT_OPTIONS)?;
        match kind {
            ValueType::String => {
                let text = read_js_string(html)?;
                convert_input(InputRef::Text(&text), &settings)
            }
            _ => {
                let slice = borrow_uint8_array(html).ok_or_else(invalid_html)?;
                convert_input(InputRef::Bytes(slice.as_ref()), &settings)
            }
        }
    });
    result
        .map(Conversion::from)
        .map_err(|failure| failure.into_error(&env))
}

/// [`convert`] for a string, which index.js passes as UTF-8 bytes (it says why).
#[napi(skip_typescript)]
pub fn convert_utf8(
    env: Env,
    html: Unknown<'_>,
    len: u32,
    options: OptionsArg<'_>,
) -> napi::Result<Conversion> {
    let result = borrow_uint8_array(html)
        .ok_or_else(invalid_html)
        .and_then(|initial| {
            let options = options_object(options)?;
            let settings = Settings::read(options.as_ref(), CONVERT_OPTIONS)?;
            // Re-read the backing pointer if options were inspected, in case a getter touched it.
            let slice = if options.is_some() {
                borrow_uint8_array(html).ok_or_else(invalid_html)?
            } else {
                initial
            };
            let bytes = slice
                .as_ref()
                .get(..len as usize)
                .ok_or_else(invalid_html)?;
            let text = std::str::from_utf8(bytes).map_err(|_| invalid_html())?;
            convert_input(InputRef::Text(text), &settings)
        });
    result
        .map(Conversion::from)
        .map_err(|failure| failure.into_error(&env))
}

/// Converts HTML to Markdown on a worker thread. With `refetch: true`, `url` and an Oxylabs Web
/// API key, HTML that is empty, a JavaScript shell, or a verification, access-denied or
/// rate-limit page is replaced by the page fetched through the Oxylabs Web API (paid requests,
/// at most `maxRequests`); a failed fetch is a warning. Without `refetch`, a key never makes a
/// request. Rejects with the errors `convert` throws.
#[napi(
    ts_args_type = "html: string | Uint8Array, options?: FetchOptions | null",
    ts_return_type = "Promise<Conversion>"
)]
pub fn convert_async(html: Unknown<'_>, options: OptionsArg<'_>) -> AsyncTask<Work> {
    // Every mistake rejects the Promise; nothing is thrown.
    let job = html_kind(html).and_then(|kind| {
        let options = options_object(options)?;
        let settings = Settings::read(options.as_ref(), ASYNC_OPTIONS)?;
        let input = match kind {
            ValueType::String => Input::Text(read_js_string(html)?),
            _ => {
                let slice = borrow_uint8_array(html).ok_or_else(invalid_html)?;
                Input::Bytes(slice.as_ref().to_vec())
            }
        };
        Ok(Job::Html(input, settings))
    });
    AsyncTask::new(Work { job: Some(job) })
}

/// [`convert_async`] for a string, which index.js passes as UTF-8 bytes. They are copied before
/// this returns, so that index.js can use its buffer again.
#[napi(skip_typescript)]
pub fn convert_async_utf8(html: Unknown<'_>, len: u32, options: OptionsArg<'_>) -> AsyncTask<Work> {
    let job = borrow_uint8_array(html)
        .ok_or_else(invalid_html)
        .and_then(|initial| {
            let options = options_object(options)?;
            let settings = Settings::read(options.as_ref(), ASYNC_OPTIONS)?;
            let slice = if options.is_some() {
                borrow_uint8_array(html).ok_or_else(invalid_html)?
            } else {
                initial
            };
            let bytes = slice
                .as_ref()
                .get(..len as usize)
                .ok_or_else(invalid_html)?;
            let text = std::str::from_utf8(bytes).map_err(|_| invalid_html())?;
            Ok(Job::Html(Input::Text(text.to_owned()), settings))
        });
    AsyncTask::new(Work { job: Some(job) })
}

/// Fetches `url` through the Oxylabs Web API and converts it. Needs a key: `oxylabsApiKey`, or
/// `OXYLABS_WEB_API_KEY` (also read from a `.env` file in the current directory or the nearest
/// parent directory that has one). Each call makes 1 to `maxRequests` (default 3) paid requests.
/// Rejects with a `ConversionError` whose `code` says why: `fallback_not_configured`,
/// `invalid_url`, `oxylabs_api_error`, `oxylabs_timeout`, `network_error`,
/// `request_limit_reached`, or `invalid_option` (an `InvalidOptionError`); no request is made for
/// a bad URL or option.
#[napi(
    ts_args_type = "url: string, options?: UrlOptions | null",
    ts_return_type = "Promise<Conversion>"
)]
pub fn convert_url(url: Either<String, Unknown<'_>>, options: OptionsArg<'_>) -> AsyncTask<Work> {
    // Every mistake rejects the Promise; nothing is thrown.
    let job = match url {
        Either::A(url) => options_object(options).and_then(|options| {
            Ok(Job::Url(
                url,
                Settings::read(options.as_ref(), URL_OPTIONS)?,
            ))
        }),
        Either::B(_) => Err(Failure::argument("The \"url\" argument must be a string")),
    };
    AsyncTask::new(Work { job: Some(job) })
}

/// What a worker thread does.
enum Job {
    Html(Input, Settings),
    Url(String, Settings),
}

/// A conversion on the libuv thread pool. A call with invalid options rejects too.
#[doc(hidden)]
pub struct Work {
    job: Option<Result<Job, Failure>>,
}

impl Task for Work {
    type Output = Result<converter::Conversion, Failure>;
    type JsValue = Conversion;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        Ok(match self.job.take() {
            Some(Ok(Job::Html(input, settings))) => convert_input(input.as_ref(), &settings),
            Some(Ok(Job::Url(url, settings))) => settings.options().and_then(|options| {
                let fetch = settings.fetch_options();
                guarded(|| {
                    let client = surface::reused_client(
                        settings.key.as_deref().map(ApiKey::new).transpose()?,
                    )?;
                    Ok(surface::convert_url(
                        &url,
                        &options,
                        client.as_ref(),
                        &fetch,
                    )?)
                })
            }),
            Some(Err(failure)) => Err(failure),
            None => Err(Failure {
                code: "internal_error",
                message: "the conversion ran twice; please report this bug".to_owned(),
                status: None,
            }),
        })
    }

    fn resolve(&mut self, env: Env, output: Self::Output) -> napi::Result<Conversion> {
        output
            .map(Conversion::from)
            .map_err(|failure| failure.into_error(&env))
    }
}

/// Runs the `htm` command with `args` (the first is the program's name) and returns its exit
/// code. For the package's `htm` program only.
#[napi(skip_typescript)]
pub fn run_htm(args: Vec<String>) -> u32 {
    u32::from(html_to_markdown_converter::cli::run(args))
}
