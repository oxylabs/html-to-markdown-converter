//! The result of a conversion.
//!
//! Its serialized form is the canonical result, the same in every language.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use serde::Serialize;
use serde::ser::{SerializeStruct, Serializer};

use crate::{Mode, tokens};

/// The version of the serialized result's shape.
const SCHEMA_VERSION: u32 = 1;

/// The result of a conversion. Its [`Display`](fmt::Display) form is the Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(
    feature = "schema",
    schemars(description = "The result of a conversion, in its canonical form.")
)]
#[non_exhaustive]
pub struct Conversion {
    /// The version of this shape.
    schema_version: u32,
    /// The mode the conversion ran in.
    mode: Mode,
    /// The Markdown.
    markdown: String,
    /// What the page says about itself.
    metadata: Metadata,
    /// Whether the HTML looks like the page's content, and why.
    signals: Signals,
    /// What the conversion had to change or leave out, in the order it happened.
    warnings: Vec<Warning>,
    /// The Markdown's token count, when tokens are counted.
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<u64>"),
        serde(skip_serializing_if = "Option::is_none")
    )]
    token_count: TokenCount,
    /// The method that counted the tokens.
    #[cfg_attr(feature = "schema", serde(skip_serializing_if = "Option::is_none"))]
    tokenizer: Option<String>,
    /// Whether the Markdown was cut to fit a token limit.
    truncated: bool,
    /// Where the converted HTML came from.
    source: Source,
}

impl Conversion {
    pub(crate) fn new(
        mode: Mode,
        markdown: String,
        metadata: Metadata,
        signals: Signals,
        warnings: Vec<Warning>,
    ) -> Conversion {
        Conversion {
            schema_version: SCHEMA_VERSION,
            mode,
            markdown,
            metadata,
            signals,
            warnings,
            token_count: TokenCount::default(),
            tokenizer: None,
            truncated: false,
            source: Source::default(),
        }
    }

    /// This result with tokens counted by `tokenizer`, and whether a token limit cut it.
    pub(crate) fn with_tokens(mut self, tokenizer: &str, truncated: bool) -> Conversion {
        self.tokenizer = Some(tokenizer.to_owned());
        self.truncated = truncated;
        self
    }

    /// The mode the conversion ran in.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The Markdown.
    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    /// The Markdown, taking ownership of it.
    pub fn into_markdown(self) -> String {
        self.markdown
    }

    /// What the page says about itself.
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }

    /// Whether the HTML looks like the page's content, and why.
    pub fn signals(&self) -> &Signals {
        &self.signals
    }

    /// What the conversion had to change or leave out, in the order it happened.
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// The Markdown's token count, when tokens are counted. It is worked out the first time it
    /// is asked for.
    pub fn token_count(&self) -> Option<u64> {
        self.tokenizer.as_ref()?;
        Some(
            *self
                .token_count
                .0
                .get_or_init(|| tokens::tokens(tokens::units(&self.markdown))),
        )
    }

    /// The method that counted the tokens.
    pub fn tokenizer(&self) -> Option<&str> {
        self.tokenizer.as_deref()
    }

    /// Whether the Markdown was cut to fit a token limit.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// Where the converted HTML came from.
    pub fn source(&self) -> &Source {
        &self.source
    }

    /// This result, saying where its HTML came from: for HTML that was fetched elsewhere, such
    /// as through the Oxylabs Web API.
    #[must_use]
    pub fn with_source(mut self, source: Source) -> Conversion {
        self.source = source;
        self
    }

    /// This result with `warning`. A warning with the same code is replaced where it stands;
    /// otherwise `warning` comes last. The code that fetched the HTML adds its warnings this way.
    #[must_use]
    pub fn with_warning(mut self, warning: Warning) -> Conversion {
        match self.warnings.iter_mut().find(|w| w.code == warning.code) {
            Some(existing) => *existing = warning,
            None => self.warnings.push(warning),
        }
        self
    }
}

/// The token count of a result's Markdown, worked out once, when first asked for. It is not
/// compared: results with the same Markdown have the same count.
#[derive(Clone, Debug, Default)]
struct TokenCount(OnceLock<u64>);

impl PartialEq for TokenCount {
    fn eq(&self, _: &TokenCount) -> bool {
        true
    }
}

impl Eq for TokenCount {}

impl Serialize for Conversion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut result = serializer.serialize_struct("Conversion", 10)?;
        result.serialize_field("schema_version", &self.schema_version)?;
        result.serialize_field("mode", &self.mode)?;
        result.serialize_field("markdown", &self.markdown)?;
        result.serialize_field("metadata", &self.metadata)?;
        result.serialize_field("signals", &self.signals)?;
        result.serialize_field("warnings", &self.warnings)?;
        match self.token_count() {
            Some(count) => result.serialize_field("token_count", &count)?,
            None => result.skip_field("token_count")?,
        }
        match &self.tokenizer {
            Some(tokenizer) => result.serialize_field("tokenizer", tokenizer)?,
            None => result.skip_field("tokenizer")?,
        }
        result.serialize_field("truncated", &self.truncated)?;
        result.serialize_field("source", &self.source)?;
        result.end()
    }
}

impl fmt::Display for Conversion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.markdown)
    }
}

/// What the page says about itself (title, description, language, links, Open Graph, JSON-LD).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct Metadata {
    /// The page title: the first `<title>`, else `og:title`, else `twitter:title`, else the
    /// first `<h1>` with text.
    pub(crate) title: Option<String>,
    /// The page description: `<meta name="description">`, else `og:description`, else
    /// `twitter:description`, else the first JSON-LD `description`.
    pub(crate) description: Option<String>,
    /// The page language, as declared: `<html lang>`, else the `content-language` meta tag.
    pub(crate) language: Option<String>,
    /// The `<link rel="canonical">` URL, resolved against the document's base URL.
    pub(crate) canonical_url: Option<String>,
    /// The URL the conversion used as the page's address.
    pub(crate) url: Option<String>,
    /// Open Graph properties (`og:`, `article:`, `book:`, `profile:`, `music:`, `video:`),
    /// each with its values in document order.
    pub(crate) open_graph: BTreeMap<String, Vec<String>>,
    /// The JSON-LD blocks that are valid JSON, in document order.
    #[serde(serialize_with = "json_values")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<serde_json::Value>"))]
    pub(crate) json_ld: Vec<String>,
}

impl Metadata {
    /// Whether the page declares metadata of its own: a description, Open Graph properties,
    /// JSON-LD or a canonical URL.
    pub(crate) fn declares(&self) -> bool {
        self.description.is_some()
            || !self.open_graph.is_empty()
            || !self.json_ld.is_empty()
            || self.canonical_url.is_some()
    }

    /// The page title.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The page description.
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// The page language, as declared.
    pub fn language(&self) -> Option<&str> {
        self.language.as_deref()
    }

    /// The canonical URL the page declares.
    pub fn canonical_url(&self) -> Option<&str> {
        self.canonical_url.as_deref()
    }

    /// The URL the conversion used as the page's address.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Open Graph properties, each with its values in document order.
    pub fn open_graph(&self) -> &BTreeMap<String, Vec<String>> {
        &self.open_graph
    }

    /// The page's JSON-LD blocks, each as compact JSON text, in document order.
    pub fn json_ld(&self) -> &[String] {
        &self.json_ld
    }
}

/// Writes JSON texts as the JSON values they are.
fn json_values<S: serde::Serializer>(texts: &[String], serializer: S) -> Result<S::Ok, S::Error> {
    use serde::ser::{Error, SerializeSeq};
    let mut seq = serializer.serialize_seq(Some(texts.len()))?;
    for text in texts {
        let value: &serde_json::value::RawValue =
            serde_json::from_str(text).map_err(S::Error::custom)?;
        seq.serialize_element(value)?;
    }
    seq.end()
}

/// Whether the HTML looks like the page's content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct Signals {
    /// What the HTML looks like.
    verdict: Verdict,
    /// Whether fetching the page again (for example through the Oxylabs Web API, with JavaScript
    /// rendering or from another country) can give its content: true for an empty page, a
    /// JavaScript app shell, a verification page, an access-denied page and a rate-limit page;
    /// false for `ok`, `thin` and error pages.
    refetch: bool,
    /// How many characters of visible text the page has.
    visible_text_chars: u64,
    /// Why the verdict was reached.
    reasons: Vec<Reason>,
}

impl Signals {
    pub(crate) fn new(verdict: Verdict, visible_text_chars: u64, reasons: Vec<Reason>) -> Signals {
        Signals {
            verdict,
            refetch: matches!(
                verdict,
                Verdict::Empty
                    | Verdict::JsShell
                    | Verdict::Challenge
                    | Verdict::AccessDenied
                    | Verdict::RateLimited
            ),
            visible_text_chars,
            reasons,
        }
    }

    /// The verdict.
    pub fn verdict(&self) -> Verdict {
        self.verdict
    }

    /// Whether the verdict is one that fetching again can fix: `empty`, `js_shell`, `challenge`,
    /// `access_denied` or `rate_limited`.
    pub fn refetch(&self) -> bool {
        self.refetch
    }

    /// How many characters of visible text the page has.
    pub fn visible_text_chars(&self) -> u64 {
        self.visible_text_chars
    }

    /// Why the verdict was reached.
    pub fn reasons(&self) -> &[Reason] {
        &self.reasons
    }
}

/// What the HTML looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Verdict {
    /// The page's content.
    Ok,
    /// Content, but very little of it.
    Thin,
    /// No content.
    Empty,
    /// A JavaScript application shell without content.
    JsShell,
    /// A verification page, such as a CAPTCHA, shown instead of the content.
    Challenge,
    /// An access-denied page.
    AccessDenied,
    /// A rate-limit page.
    RateLimited,
    /// An error page.
    ErrorPage,
}

impl Verdict {
    /// The canonical name, for example `js_shell`.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Ok => "ok",
            Verdict::Thin => "thin",
            Verdict::Empty => "empty",
            Verdict::JsShell => "js_shell",
            Verdict::Challenge => "challenge",
            Verdict::AccessDenied => "access_denied",
            Verdict::RateLimited => "rate_limited",
            Verdict::ErrorPage => "error_page",
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One reason behind a verdict.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct Reason {
    /// The stable reason code.
    code: String,
    /// What was found.
    detail: String,
}

impl Reason {
    pub(crate) fn new(code: String, detail: String) -> Reason {
        Reason { code, detail }
    }

    /// The stable reason code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// What was found.
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

/// Something the conversion changed or left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct Warning {
    /// The stable warning code.
    code: WarningCode,
    /// One short line: what happened and, where you can act, what to do. It may change.
    message: String,
    /// How many times it happened.
    count: u64,
}

impl Warning {
    /// A warning: its code, its message (one short line), and how many times it happened.
    pub fn new(code: WarningCode, message: String, count: u64) -> Warning {
        Warning {
            code,
            message,
            count,
        }
    }

    /// The stable warning code.
    pub fn code(&self) -> WarningCode {
        self.code
    }

    /// One short line: what happened and, where you can act, what to do.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// How many times it happened.
    pub fn count(&self) -> u64 {
        self.count
    }
}

/// The stable warning codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum WarningCode {
    /// The input has no HTML tags, so it was converted as text.
    InputNotHtml,
    /// The page is a frameset; the pages of its frames were not fetched.
    FramesetIgnored,
    /// Byte input had sequences that are invalid in its encoding; each became U+FFFD.
    InvalidBytesReplaced,
    /// Content nested deeper than `max_depth`, or lists, quotes or definition lists nested
    /// deeper than 32 levels, was flattened into its deepest kept level.
    DepthLimitFlattened,
    /// The page makes more elements, or more attribute text, than the limits allow for its size, so
    /// the converter stopped building it there and the rest of the page was left out.
    NodeLimitReached,
    /// Relative URLs were kept as written: no base URL is known, or the page has so many
    /// relative URLs that making them all absolute would make the output far larger than the
    /// page.
    RelativeUrlsUnresolved,
    /// A link or image with a scheme such as `javascript:` or `data:` was replaced by its text.
    UnsafeUrlRemoved,
    /// A link inside another link was reduced to its text.
    NestedLinkFlattened,
    /// An image with a `data:` source was replaced by its alt text.
    DataUriOmitted,
    /// An ordered list had a number CommonMark cannot write, so it was written unordered.
    ListNumberOutOfRange,
    /// A table with merged cells, a table inside, code of several lines in a cell, or rows that
    /// a pipe table would pad with thousands of empty cells was passed through as HTML.
    TableSimplified,
    /// A JSON-LD block was not valid JSON, so the metadata leaves it out.
    JsonLdInvalid,
    /// The HTML looks like a page that does not show the content: an empty page, an app shell,
    /// a verification, access-denied or rate-limit page, or an error page.
    ContentUnusable,
    /// `llm` mode could not tell the main content apart, so it kept the whole page (without
    /// its boilerplate).
    ExtractionFallback,
    /// `llm` mode kept nothing of a page with text: all of it is in menus, page headers and
    /// footers or other parts it leaves out, which `full` mode keeps.
    NoMainContent,
    /// The `llm` output was cut to fit `max_tokens`.
    Truncated,
    /// `max_tokens` was set in `full` mode, which never cuts its output.
    MaxTokensIgnored,
    /// The page was not refetched: refetching is off, or it is on but no Oxylabs Web API key
    /// is set.
    FallbackNotConfigured,
    /// The page was not refetched: its URL is unknown.
    FallbackNoUrl,
    /// The page was fetched through the Oxylabs Web API (paid requests were made).
    FetchedViaOxylabs,
    /// Fetching the page through the Oxylabs Web API failed; the result is of the given HTML.
    FallbackFailed,
}

impl WarningCode {
    /// Whether a command line or an agent should be told: the user can act on the warning, or
    /// it explains output that is missing or cut. The others note details of the conversion,
    /// which stay in the result.
    pub fn is_shown(self) -> bool {
        match self {
            WarningCode::InputNotHtml
            | WarningCode::FramesetIgnored
            | WarningCode::InvalidBytesReplaced
            | WarningCode::RelativeUrlsUnresolved
            | WarningCode::NodeLimitReached
            | WarningCode::ContentUnusable
            | WarningCode::NoMainContent
            | WarningCode::Truncated
            | WarningCode::MaxTokensIgnored
            | WarningCode::FallbackNotConfigured
            | WarningCode::FallbackNoUrl
            | WarningCode::FetchedViaOxylabs
            | WarningCode::FallbackFailed => true,
            WarningCode::DepthLimitFlattened
            | WarningCode::UnsafeUrlRemoved
            | WarningCode::NestedLinkFlattened
            | WarningCode::DataUriOmitted
            | WarningCode::ListNumberOutOfRange
            | WarningCode::TableSimplified
            | WarningCode::JsonLdInvalid
            | WarningCode::ExtractionFallback => false,
        }
    }

    /// The canonical name, for example `depth_limit_flattened`.
    pub fn as_str(self) -> &'static str {
        match self {
            WarningCode::InputNotHtml => "input_not_html",
            WarningCode::FramesetIgnored => "frameset_ignored",
            WarningCode::InvalidBytesReplaced => "invalid_bytes_replaced",
            WarningCode::DepthLimitFlattened => "depth_limit_flattened",
            WarningCode::NodeLimitReached => "node_limit_reached",
            WarningCode::RelativeUrlsUnresolved => "relative_urls_unresolved",
            WarningCode::UnsafeUrlRemoved => "unsafe_url_removed",
            WarningCode::NestedLinkFlattened => "nested_link_flattened",
            WarningCode::DataUriOmitted => "data_uri_omitted",
            WarningCode::ListNumberOutOfRange => "list_number_out_of_range",
            WarningCode::TableSimplified => "table_simplified",
            WarningCode::JsonLdInvalid => "json_ld_invalid",
            WarningCode::ContentUnusable => "content_unusable",
            WarningCode::ExtractionFallback => "extraction_fallback",
            WarningCode::NoMainContent => "no_main_content",
            WarningCode::Truncated => "truncated",
            WarningCode::MaxTokensIgnored => "max_tokens_ignored",
            WarningCode::FallbackNotConfigured => "fallback_not_configured",
            WarningCode::FallbackNoUrl => "fallback_no_url",
            WarningCode::FetchedViaOxylabs => "fetched_via_oxylabs",
            WarningCode::FallbackFailed => "fallback_failed",
        }
    }
}

impl fmt::Display for WarningCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where the converted HTML came from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[non_exhaustive]
pub struct Source {
    /// Where the HTML came from.
    kind: SourceKind,
    /// The final URL after redirects, when the page was fetched.
    final_url: Option<String>,
    /// The fetch request's id, for support.
    request_id: Option<String>,
    /// How many fetch requests were made.
    requests: u32,
}

impl Source {
    /// HTML fetched through the Oxylabs Web API: the page's URL after redirects, the request's
    /// id, and how many requests were made.
    pub fn fetched(
        final_url: impl Into<String>,
        request_id: Option<String>,
        requests: u32,
    ) -> Source {
        Source {
            kind: SourceKind::Oxylabs,
            final_url: Some(final_url.into()),
            request_id,
            requests,
        }
    }

    /// Where the HTML came from.
    pub fn kind(&self) -> SourceKind {
        self.kind
    }

    /// The final URL after redirects, when the page was fetched.
    pub fn final_url(&self) -> Option<&str> {
        self.final_url.as_deref()
    }

    /// The fetch request's id, for support.
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// How many fetch requests were made.
    pub fn requests(&self) -> u32 {
        self.requests
    }
}

/// Where the HTML came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceKind {
    /// The caller passed it.
    #[default]
    Input,
    /// It was fetched through the Oxylabs Web API.
    Oxylabs,
}

impl SourceKind {
    /// The canonical name: `input` or `oxylabs`.
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::Input => "input",
            SourceKind::Oxylabs => "oxylabs",
        }
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
