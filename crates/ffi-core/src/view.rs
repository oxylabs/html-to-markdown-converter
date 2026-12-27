//! Read-only C layout (`htm_view`) over a finished [`Conversion`], plus lazy cached JSON.

use std::ptr;
use std::sync::OnceLock;

use html_to_markdown_converter::Conversion;

/// Canonical result schema version written into every [`HtmView`].
const SCHEMA_VERSION: u64 = 1;

/// Non-NULL static address used for present empty strings so callers can tell them apart from
/// absent (NULL) values without ever seeing a dangling pointer.
static EMPTY_BYTE: u8 = 0;

/// A text of a result: UTF-8, not NUL-terminated, owned by the result. `ptr` is NULL only for
/// an absent value (JSON `null`); a present value, even an empty one, has a non-NULL `ptr`
/// readable for `len` bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HtmStr {
    /// Start of the UTF-8 bytes, or NULL when absent.
    pub ptr: *const u8,
    /// Length in bytes (always 0 when `ptr` is NULL).
    pub len: usize,
}

impl HtmStr {
    /// Absent text (JSON `null`).
    pub(crate) const ABSENT: HtmStr = HtmStr {
        ptr: ptr::null(),
        len: 0,
    };
}

/// An Open Graph property: its name and its values in document order.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HtmProperty {
    /// The property name (for example `"og:title"`).
    pub name: HtmStr,
    /// Start of the property's values, or NULL when `values_len` is 0.
    pub values: *const HtmStr,
    /// Number of entries in `values`.
    pub values_len: usize,
}

/// One reason behind the page's verdict.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HtmReason {
    /// The stable reason code.
    pub code: HtmStr,
    /// What was observed.
    pub detail: HtmStr,
}

/// One warning emitted during conversion or refetching.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HtmWarning {
    /// The stable warning code.
    pub code: HtmStr,
    /// Human-readable summary of what happened.
    pub message: HtmStr,
    /// Number of occurrences.
    pub count: u64,
}

/// A finished conversion, as `result.schema.json` describes it. Every member is 8 or 16 bytes
/// (no padding on 64-bit platforms); booleans are `0` or `1`. The layout is fixed for ABI
/// version 2.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct HtmView {
    /// Result schema version (`1`).
    pub schema_version: u64,
    /// Conversion mode: `"llm"` or `"full"`.
    pub mode: HtmStr,
    /// Converted UTF-8 Markdown with LF line endings.
    pub markdown: HtmStr,
    /// Page title, or absent.
    pub title: HtmStr,
    /// Page description, or absent.
    pub description: HtmStr,
    /// Declared page language, or absent.
    pub language: HtmStr,
    /// Resolved canonical URL, or absent.
    pub canonical_url: HtmStr,
    /// Page URL used as the base address, or absent.
    pub url: HtmStr,
    /// Open Graph properties sorted by name (matching canonical JSON), or NULL when empty.
    pub open_graph: *const HtmProperty,
    /// Number of entries in `open_graph`.
    pub open_graph_len: usize,
    /// Valid JSON-LD blocks in document order as exact compact JSON text, or NULL when empty.
    pub json_ld: *const HtmStr,
    /// Number of entries in `json_ld`.
    pub json_ld_len: usize,
    /// Quality verdict (for example `"ok"`, `"thin"`, `"challenge"`).
    pub verdict: HtmStr,
    /// `1` when re-fetching can recover content, else `0`.
    pub refetch: u64,
    /// Count of visible text characters on the page.
    pub visible_text_chars: u64,
    /// Reasons behind `verdict`, or NULL when empty.
    pub reasons: *const HtmReason,
    /// Number of entries in `reasons`.
    pub reasons_len: usize,
    /// Warnings emitted during conversion or refetching, or NULL when empty.
    pub warnings: *const HtmWarning,
    /// Number of entries in `warnings`.
    pub warnings_len: usize,
    /// `1` when `max_tokens` cut the Markdown, else `0`.
    pub truncated: u64,
    /// Source kind: `"input"` or `"oxylabs"`.
    pub source_kind: HtmStr,
    /// Final URL after redirects when fetched, or absent.
    pub source_final_url: HtmStr,
    /// Fetch request identifier when fetched, or absent.
    pub source_request_id: HtmStr,
    /// Number of fetch requests made (`0` for direct input).
    pub source_requests: u64,
    /// `1` when `token_count` is present, `0` when absent (JSON `null`/omitted).
    pub has_token_count: u64,
    /// Estimated token count when `has_token_count` is `1`, else `0`.
    pub token_count: u64,
    /// Token counting method (for example `"estimate-v1"`), or absent.
    pub tokenizer: HtmStr,
}

impl HtmView {
    const ZEROED: HtmView = HtmView {
        schema_version: 0,
        mode: HtmStr::ABSENT,
        markdown: HtmStr::ABSENT,
        title: HtmStr::ABSENT,
        description: HtmStr::ABSENT,
        language: HtmStr::ABSENT,
        canonical_url: HtmStr::ABSENT,
        url: HtmStr::ABSENT,
        open_graph: ptr::null(),
        open_graph_len: 0,
        json_ld: ptr::null(),
        json_ld_len: 0,
        verdict: HtmStr::ABSENT,
        refetch: 0,
        visible_text_chars: 0,
        reasons: ptr::null(),
        reasons_len: 0,
        warnings: ptr::null(),
        warnings_len: 0,
        truncated: 0,
        source_kind: HtmStr::ABSENT,
        source_final_url: HtmStr::ABSENT,
        source_request_id: HtmStr::ABSENT,
        source_requests: 0,
        has_token_count: 0,
        token_count: 0,
        tokenizer: HtmStr::ABSENT,
    };
}

// The packages read `htm_view` at the fixed 64-bit offsets below, so a build for any other
// pointer width would hand them a layout they misread.
#[cfg(not(target_pointer_width = "64"))]
compile_error!("libhtm and htmjni are built only for 64-bit targets (ABI version 2 layout)");

// Compile-time layout assertions (ABI version 2, zero padding).
const _: () = {
    use std::mem::{align_of, offset_of, size_of};

    assert!(size_of::<HtmStr>() == 16);
    assert!(align_of::<HtmStr>() == 8);
    assert!(offset_of!(HtmStr, ptr) == 0);
    assert!(offset_of!(HtmStr, len) == 8);

    assert!(size_of::<HtmProperty>() == 32);
    assert!(align_of::<HtmProperty>() == 8);
    assert!(offset_of!(HtmProperty, name) == 0);
    assert!(offset_of!(HtmProperty, values) == 16);
    assert!(offset_of!(HtmProperty, values_len) == 24);

    assert!(size_of::<HtmReason>() == 32);
    assert!(align_of::<HtmReason>() == 8);
    assert!(offset_of!(HtmReason, code) == 0);
    assert!(offset_of!(HtmReason, detail) == 16);

    assert!(size_of::<HtmWarning>() == 40);
    assert!(align_of::<HtmWarning>() == 8);
    assert!(offset_of!(HtmWarning, code) == 0);
    assert!(offset_of!(HtmWarning, message) == 16);
    assert!(offset_of!(HtmWarning, count) == 32);

    assert!(size_of::<HtmView>() == 312);
    assert!(align_of::<HtmView>() == 8);
    assert!(offset_of!(HtmView, schema_version) == 0);
    assert!(offset_of!(HtmView, mode) == 8);
    assert!(offset_of!(HtmView, markdown) == 24);
    assert!(offset_of!(HtmView, title) == 40);
    assert!(offset_of!(HtmView, description) == 56);
    assert!(offset_of!(HtmView, language) == 72);
    assert!(offset_of!(HtmView, canonical_url) == 88);
    assert!(offset_of!(HtmView, url) == 104);
    assert!(offset_of!(HtmView, open_graph) == 120);
    assert!(offset_of!(HtmView, open_graph_len) == 128);
    assert!(offset_of!(HtmView, json_ld) == 136);
    assert!(offset_of!(HtmView, json_ld_len) == 144);
    assert!(offset_of!(HtmView, verdict) == 152);
    assert!(offset_of!(HtmView, refetch) == 168);
    assert!(offset_of!(HtmView, visible_text_chars) == 176);
    assert!(offset_of!(HtmView, reasons) == 184);
    assert!(offset_of!(HtmView, reasons_len) == 192);
    assert!(offset_of!(HtmView, warnings) == 200);
    assert!(offset_of!(HtmView, warnings_len) == 208);
    assert!(offset_of!(HtmView, truncated) == 216);
    assert!(offset_of!(HtmView, source_kind) == 224);
    assert!(offset_of!(HtmView, source_final_url) == 240);
    assert!(offset_of!(HtmView, source_request_id) == 256);
    assert!(offset_of!(HtmView, source_requests) == 272);
    assert!(offset_of!(HtmView, has_token_count) == 280);
    assert!(offset_of!(HtmView, token_count) == 288);
    assert!(offset_of!(HtmView, tokenizer) == 296);
};

/// A present text as an [`HtmStr`]: empty strings point at [`EMPTY_BYTE`], never NULL or dangling.
pub(crate) fn present_str(text: &str) -> HtmStr {
    HtmStr {
        ptr: if text.is_empty() {
            &raw const EMPTY_BYTE
        } else {
            text.as_ptr()
        },
        len: text.len(),
    }
}

/// An optional text as an [`HtmStr`]: `None` becomes `(NULL, 0)`.
pub(crate) fn optional_str(text: Option<&str>) -> HtmStr {
    text.map_or(HtmStr::ABSENT, present_str)
}

/// `(ptr, len)` for a view array: NULL when empty, avoiding Rust's non-NULL dangling pointer.
fn slice_ptr<T>(slice: &[T]) -> (*const T, usize) {
    if slice.is_empty() {
        (ptr::null(), 0)
    } else {
        (slice.as_ptr(), slice.len())
    }
}

/// `(has_token_count, token_count)` pair for [`HtmView`].
pub(crate) fn token_count_fields(count: Option<u64>) -> (u64, u64) {
    match count {
        Some(value) => (1, value),
        None => (0, 0),
    }
}

/// A finished conversion together with its pre-built C view, backing slice storage, and lazily
/// populated canonical JSON.
///
/// Always lives inside a heap-allocated `Box<HtmResult>` whose address never changes once
/// [`Converted::init_view`] runs. Declaration order ensures backing slices drop before
/// `conversion`.
#[derive(Debug)]
pub(crate) struct Converted {
    view: HtmView,
    open_graph: Box<[HtmProperty]>,
    open_graph_values: Box<[HtmStr]>,
    json_ld: Box<[HtmStr]>,
    reasons: Box<[HtmReason]>,
    warnings: Box<[HtmWarning]>,
    json: OnceLock<Option<String>>,
    conversion: Conversion,
}

const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Conversion>();
    assert_send_sync::<OnceLock<Option<String>>>();
};

// SAFETY: `Conversion` and `OnceLock<Option<String>>` are `Send`. Every raw pointer stored in
// `view` and `open_graph` points either to static immutable memory or to heap buffers owned by
// `self.conversion` or `self`'s boxed slices, which are never mutated or moved after `init_view`.
// Moving `Box<HtmResult>` across threads preserves every pointed-to address and its provenance.
unsafe impl Send for Converted {}

// SAFETY: `Conversion` and `OnceLock<Option<String>>` are `Sync`. After `init_view` completes
// before the handle is published, `view`, all backing slices, and every text inside `conversion`
// are strictly read-only, while `json` synchronizes first-time initialization via `OnceLock`.
unsafe impl Sync for Converted {}

impl Converted {
    /// Wraps `conversion` before it is placed into its final `Box<HtmResult>`. Call
    /// [`Converted::init_view`] immediately after boxing.
    pub(crate) fn uninit(conversion: Conversion) -> Converted {
        Converted {
            view: HtmView::ZEROED,
            open_graph: Box::default(),
            open_graph_values: Box::default(),
            json_ld: Box::default(),
            reasons: Box::default(),
            warnings: Box::default(),
            json: OnceLock::new(),
            conversion,
        }
    }

    /// Populates backing slices and `self.view` in place once `self` is at its final heap address.
    ///
    /// Each backing slice is stored in `self` before any raw pointer into it is taken, so no
    /// `Box<[T]>` moves after pointers to its elements exist.
    pub(crate) fn init_view(&mut self) {
        // Compute and cache the token count before deriving any pointers into `self.conversion`.
        let (has_token_count, token_count) = token_count_fields(self.conversion.token_count());

        let og = self.conversion.metadata().open_graph();
        if !og.is_empty() {
            let total_values: usize = og.values().map(Vec::len).sum();
            let mut values = Vec::with_capacity(total_values);
            for list in og.values() {
                for item in list {
                    values.push(present_str(item));
                }
            }
            self.open_graph_values = values.into_boxed_slice();

            let mut props = Vec::with_capacity(og.len());
            let mut offset = 0usize;
            for (name, list) in og {
                let count = list.len();
                let (values_ptr, values_len) = self
                    .open_graph_values
                    .get(offset..offset + count)
                    .map_or((ptr::null(), 0), slice_ptr);
                offset += count;
                props.push(HtmProperty {
                    name: present_str(name),
                    values: values_ptr,
                    values_len,
                });
            }
            self.open_graph = props.into_boxed_slice();
        }

        let raw_json_ld = self.conversion.metadata().json_ld();
        if !raw_json_ld.is_empty() {
            let mut items = Vec::with_capacity(raw_json_ld.len());
            for block in raw_json_ld {
                items.push(present_str(block));
            }
            self.json_ld = items.into_boxed_slice();
        }

        let raw_reasons = self.conversion.signals().reasons();
        if !raw_reasons.is_empty() {
            let mut items = Vec::with_capacity(raw_reasons.len());
            for reason in raw_reasons {
                items.push(HtmReason {
                    code: present_str(reason.code()),
                    detail: present_str(reason.detail()),
                });
            }
            self.reasons = items.into_boxed_slice();
        }

        let raw_warnings = self.conversion.warnings();
        if !raw_warnings.is_empty() {
            let mut items = Vec::with_capacity(raw_warnings.len());
            for warning in raw_warnings {
                items.push(HtmWarning {
                    code: present_str(warning.code().as_str()),
                    message: present_str(warning.message()),
                    count: warning.count(),
                });
            }
            self.warnings = items.into_boxed_slice();
        }

        let metadata = self.conversion.metadata();
        let signals = self.conversion.signals();
        let source = self.conversion.source();
        let (open_graph, open_graph_len) = slice_ptr(&self.open_graph);
        let (json_ld, json_ld_len) = slice_ptr(&self.json_ld);
        let (reasons, reasons_len) = slice_ptr(&self.reasons);
        let (warnings, warnings_len) = slice_ptr(&self.warnings);

        self.view = HtmView {
            schema_version: SCHEMA_VERSION,
            mode: present_str(self.conversion.mode().as_str()),
            markdown: present_str(self.conversion.markdown()),
            title: optional_str(metadata.title()),
            description: optional_str(metadata.description()),
            language: optional_str(metadata.language()),
            canonical_url: optional_str(metadata.canonical_url()),
            url: optional_str(metadata.url()),
            open_graph,
            open_graph_len,
            json_ld,
            json_ld_len,
            verdict: present_str(signals.verdict().as_str()),
            refetch: u64::from(signals.refetch()),
            visible_text_chars: signals.visible_text_chars(),
            reasons,
            reasons_len,
            warnings,
            warnings_len,
            truncated: u64::from(self.conversion.truncated()),
            source_kind: present_str(source.kind().as_str()),
            source_final_url: optional_str(source.final_url()),
            source_request_id: optional_str(source.request_id()),
            source_requests: u64::from(source.requests()),
            has_token_count,
            token_count,
            tokenizer: optional_str(self.conversion.tokenizer()),
        };
    }

    /// Stable pointer to the view owned by this result.
    pub(crate) fn view_ptr(&self) -> *const HtmView {
        &raw const self.view
    }

    /// Canonical result JSON, serialized once on first request and cached for the handle's life;
    /// `None` if it could not be written, which the header documents as a bug (a `Conversion`
    /// holds only strings, numbers and JSON-LD the core has already parsed).
    pub(crate) fn json(&self) -> Option<&str> {
        self.json
            .get_or_init(|| serde_json::to_string(&self.conversion).ok())
            .as_deref()
    }
}
