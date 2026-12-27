//! Errors as JavaScript `Error`s with a stable `code`, and the guard that turns a panic into
//! one.

use std::panic::{self, AssertUnwindSafe};

use html_to_markdown_converter as converter;
use html_to_markdown_converter::fetch;
use napi::bindgen_prelude::JsObjectValue;
use napi::{Env, JsError, JsTypeError, JsValue};

use crate::options::js_names;

/// Node's code for an argument of the wrong type.
const ARGUMENT_TYPE: &str = "ERR_INVALID_ARG_TYPE";

/// Why a call failed: a stable code and a message.
#[doc(hidden)]
pub struct Failure {
    pub(crate) code: &'static str,
    pub(crate) message: String,
    /// The HTTP status of an Oxylabs Web API error answer.
    pub(crate) status: Option<u16>,
}

impl Failure {
    pub(crate) fn invalid(message: String) -> Failure {
        Failure {
            code: "invalid_option",
            message,
            status: None,
        }
    }

    /// An argument of the wrong type: a `TypeError` with Node's code for it.
    pub(crate) fn argument(message: &str) -> Failure {
        Failure {
            code: ARGUMENT_TYPE,
            message: message.to_owned(),
            status: None,
        }
    }

    /// A JavaScript `Error` whose `code` is the failure's code, with a `status` for an error
    /// answer of the Web API; a `TypeError` for an argument of the wrong type.
    pub(crate) fn into_error(self, env: &Env) -> napi::Error {
        let error = napi::Error::new(Code(self.code), self.message);
        if self.code == ARGUMENT_TYPE {
            return napi::Error::from(JsTypeError::from(error).into_unknown(*env));
        }
        let error = JsError::from(error).into_unknown(*env);
        if let Some(status) = self.status
            && let Ok(mut object) = error.coerce_to_object()
            && object
                .set_named_property("status", u32::from(status))
                .is_ok()
        {
            return napi::Error::from(object.to_unknown());
        }
        napi::Error::from(error)
    }
}

impl From<fetch::Error> for Failure {
    fn from(error: fetch::Error) -> Failure {
        Failure {
            code: error.code(),
            message: js_names(&error.to_string()),
            status: error.status(),
        }
    }
}

impl From<converter::Error> for Failure {
    fn from(error: converter::Error) -> Failure {
        Failure {
            code: error.code(),
            message: js_names(&error.to_string()),
            status: None,
        }
    }
}

/// An error code, as napi-rs wants it.
struct Code(&'static str);

impl AsRef<str> for Code {
    fn as_ref(&self) -> &str {
        self.0
    }
}

/// Runs `work`, turning a panic into an `internal_error`.
pub(crate) fn guarded<T>(work: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| {
        Err(Failure {
            code: "internal_error",
            message: "the conversion failed unexpectedly; please report this bug".to_owned(),
            status: None,
        })
    })
}
