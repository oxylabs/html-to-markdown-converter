//! The native module of the Python package: the core's conversion and the Oxylabs Web API
//! fallback, with options in their canonical JSON form and each result's fields as Python
//! values, and the `htm` command. The Python layer gives them their Python shape.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::panic::{self, AssertUnwindSafe};

use html_to_markdown_converter::fetch::__private::{self as surface, Names};
use html_to_markdown_converter::fetch::{ApiKey, Error, FetchOptions, JsRender};
use html_to_markdown_converter::{Conversion, Options};
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyTypeError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyString, PyTuple, PyType};
use serde::Deserialize;

create_exception!(
    _native,
    NativeError,
    PyException,
    "A failed conversion: its arguments are the error's code, its message and, for an error of the Web API, its HTTP status."
);

/// How the package's messages name its refetch switch and its URL option.
const NAMES: Names = Names {
    switch: "refetch=True",
    url: "url",
};

/// The input, copied out of Python objects so the conversion runs without the interpreter.
enum Input {
    Text(String),
    Bytes(Vec<u8>),
}

/// The fallback's settings, in their canonical JSON names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fallback {
    #[serde(default)]
    refetch: bool,
    #[serde(default)]
    js_render: Option<bool>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    max_requests: Option<u32>,
}

impl Fallback {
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
}

/// Converts `html` (`str`, `bytes` or `bytearray`) with `options`, a JSON object of canonical
/// option names, and returns the result's fields and the result (see [`fields`]). When the HTML
/// is not the page's content, the fallback in `fallback` (JSON) runs, with `key` or the
/// environment's key. Lone surrogates in `str` input become U+FFFD.
#[pyfunction]
#[pyo3(signature = (html, options, fallback, key=None))]
fn convert<'py>(
    py: Python<'py>,
    html: &Bound<'py, PyAny>,
    options: &str,
    fallback: &str,
    key: Option<String>,
) -> PyResult<Bound<'py, PyTuple>> {
    let input = if let Ok(text) = html.cast::<PyString>() {
        Input::Text(text_of(text)?)
    } else if let Ok(bytes) = html.cast::<PyBytes>() {
        Input::Bytes(bytes.as_bytes().to_vec())
    } else if let Ok(bytes) = html.cast::<PyByteArray>() {
        Input::Bytes(bytes.to_vec())
    } else {
        return Err(PyTypeError::new_err(format!(
            "html must be str or bytes, not {}",
            html.get_type().name()?
        )));
    };
    let (options, fallback) = settings(options, fallback)?;
    let fetch = fallback.fetch_options();
    let refetch = fallback.refetch;
    // Checked whether or not the call refetches, so a mistake shows at once.
    surface::check(&fetch)
        .map_err(|error| NativeError::new_err((error.code(), error.to_string())))?;
    run(py, move || {
        let conversion = match &input {
            Input::Text(text) => html_to_markdown_converter::convert(text, &options),
            Input::Bytes(bytes) => html_to_markdown_converter::convert_bytes(bytes, &options),
        }?;
        // Without the switch, the result is the core's, as in every language.
        if !refetch {
            return Ok(conversion);
        }
        // Only a page that is not its content needs the client (and the environment read).
        let client = if conversion.signals().refetch() {
            surface::reused_client(key.as_deref().map(ApiKey::new).transpose()?)?
        } else {
            None
        };
        surface::refetch(conversion, &options, client.as_ref(), &fetch, NAMES)
    })
}

/// Fetches `url` through the Oxylabs Web API and converts it, as [`convert`] does.
#[pyfunction]
#[pyo3(signature = (url, options, fallback, key=None))]
fn convert_url<'py>(
    py: Python<'py>,
    url: String,
    options: &str,
    fallback: &str,
    key: Option<String>,
) -> PyResult<Bound<'py, PyTuple>> {
    let (options, fallback) = settings(options, fallback)?;
    let fetch = fallback.fetch_options();
    run(py, move || {
        let client = surface::reused_client(key.as_deref().map(ApiKey::new).transpose()?)?;
        surface::convert_url(&url, &options, client.as_ref(), &fetch)
    })
}

fn settings(options: &str, fallback: &str) -> PyResult<(Options, Fallback)> {
    let options: Options = serde_json::from_str(options).map_err(|error| {
        NativeError::new_err(("invalid_option", format!("invalid options: {error}")))
    })?;
    let fallback: Fallback = serde_json::from_str(fallback).map_err(|error| {
        NativeError::new_err((
            "invalid_option",
            format!("invalid fallback options: {error}"),
        ))
    })?;
    Ok((options, fallback))
}

/// Runs `work` without the interpreter, catching panics, and returns its result as [`fields`]
/// does.
fn run(
    py: Python<'_>,
    work: impl FnOnce() -> Result<Conversion, Error> + Send,
) -> PyResult<Bound<'_, PyTuple>> {
    let outcome = py.detach(move || panic::catch_unwind(AssertUnwindSafe(work)));
    let conversion = match outcome {
        Ok(Ok(conversion)) => conversion,
        Ok(Err(error)) => {
            return Err(NativeError::new_err((
                error.code(),
                error.to_string(),
                error.status(),
            )));
        }
        Err(_) => {
            return Err(NativeError::new_err((
                "internal_error",
                "the conversion failed unexpectedly; please report this bug",
            )));
        }
    };
    fields(py, conversion)
}

/// A result's fields in the order of its dataclasses, each JSON-LD block as its JSON text.
type Fields<'a> = (
    &'a str,
    &'static str,
    (
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        Option<&'a str>,
        &'a BTreeMap<String, Vec<String>>,
        &'a [String],
    ),
    (&'static str, bool, u64, Vec<(&'a str, &'a str)>),
    Vec<(&'a str, &'a str, u64)>,
    bool,
    (&'static str, Option<&'a str>, Option<&'a str>, u32),
    Option<u64>,
    Option<&'a str>,
);

/// `(fields, result)`: the conversion's [`Fields`] as Python values, and the conversion itself
/// as a [`NativeResult`], for its canonical JSON.
fn fields(py: Python<'_>, conversion: Conversion) -> PyResult<Bound<'_, PyTuple>> {
    let metadata = conversion.metadata();
    let signals = conversion.signals();
    let source = conversion.source();
    let fields: Fields<'_> = (
        conversion.markdown(),
        conversion.mode().as_str(),
        (
            metadata.title(),
            metadata.description(),
            metadata.language(),
            metadata.canonical_url(),
            metadata.url(),
            metadata.open_graph(),
            metadata.json_ld(),
        ),
        (
            signals.verdict().as_str(),
            signals.refetch(),
            signals.visible_text_chars(),
            signals
                .reasons()
                .iter()
                .map(|reason| (reason.code(), reason.detail()))
                .collect(),
        ),
        conversion
            .warnings()
            .iter()
            .map(|warning| (warning.code().as_str(), warning.message(), warning.count()))
            .collect(),
        conversion.truncated(),
        (
            source.kind().as_str(),
            source.final_url(),
            source.request_id(),
            source.requests(),
        ),
        conversion.token_count(),
        conversion.tokenizer(),
    );
    let fields = fields.into_pyobject(py)?;
    let result = Bound::new(py, NativeResult(Canonical::Conversion(conversion)))?;
    (fields, result).into_pyobject(py)
}

/// A finished conversion, kept for its canonical JSON. Immutable, so free-threaded Python may
/// read it from many threads.
#[pyclass(frozen, name = "Result", module = "html_to_markdown_converter._native")]
struct NativeResult(Canonical);

/// What a [`NativeResult`] makes its JSON from.
#[expect(
    clippy::large_enum_variant,
    reason = "each result is one Python object either way; boxing would add an allocation to every conversion"
)]
enum Canonical {
    Conversion(Conversion),
    /// The JSON of a result rebuilt by `pickle`.
    Json(String),
}

#[pymethods]
impl NativeResult {
    /// The result that `json` gives back, as `pickle` rebuilds it.
    #[new]
    fn new(json: String) -> NativeResult {
        NativeResult(Canonical::Json(json))
    }

    /// The result in its canonical JSON form, the same in every language.
    fn json(&self) -> PyResult<String> {
        match &self.0 {
            Canonical::Conversion(conversion) => {
                serde_json::to_string(conversion).map_err(|error| {
                    NativeError::new_err((
                        "internal_error",
                        format!("the result could not be written: {error}"),
                    ))
                })
            }
            Canonical::Json(json) => Ok(json.clone()),
        }
    }

    /// Pickles the result as its JSON.
    fn __reduce__<'py>(
        slf: &Bound<'py, NativeResult>,
    ) -> PyResult<(Bound<'py, PyType>, (String,))> {
        Ok((slf.get_type(), (slf.get().json()?,)))
    }
}

/// The text of a Python string. Each lone surrogate, which UTF-8 cannot hold, becomes one
/// U+FFFD, as in the other languages.
fn text_of(text: &Bound<'_, PyString>) -> PyResult<String> {
    if let Ok(text) = text.to_str() {
        return Ok(text.to_owned());
    }
    let encoded = text.call_method1("encode", ("utf-16-le", "surrogatepass"))?;
    let bytes = encoded.cast::<PyBytes>()?.as_bytes();
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair));
    Ok(char::decode_utf16(units)
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect())
}

/// Runs the `htm` command with `args` (the first is the program name) and returns its exit
/// code. The interpreter is released for the whole run, which for `htm mcp` lasts until
/// standard input closes.
#[pyfunction]
fn cli(py: Python<'_>, args: Vec<OsString>) -> u8 {
    py.detach(move || html_to_markdown_converter::cli::run(args))
}

// Each conversion works on its own copy of the input, and the only state kept between calls
// (the last Oxylabs client) is behind a lock, so free-threaded Python may call the module from
// many threads at once.
#[pymodule(gil_used = false)]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(convert, module)?)?;
    module.add_function(wrap_pyfunction!(convert_url, module)?)?;
    module.add_function(wrap_pyfunction!(cli, module)?)?;
    module.add_class::<NativeResult>()?;
    module.add("NativeError", module.py().get_type::<NativeError>())?;
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
