//! The result of a conversion as plain JavaScript objects.

use std::collections::BTreeMap;

use html_to_markdown_converter as converter;
use napi_derive::napi;

/// The values of a result.
// index.js makes a `Conversion` of them, the class that dts-header.d.ts declares, with its
// methods; TypeScript merges it with this interface. Everything is copied out in the call, and
// the Rust result freed: Node.js frees what a JavaScript object owns only when the event loop
// next turns, so a loop of synchronous calls would keep every result.
#[napi(object, use_nullable = true)]
pub struct Conversion {
    /// The Markdown.
    #[napi(readonly)]
    pub markdown: String,
    /// The mode the conversion ran in.
    #[napi(readonly, ts_type = "'llm' | 'full'")]
    pub mode: String,
    /// What the page says about itself.
    #[napi(readonly)]
    pub metadata: Metadata,
    /// Whether the HTML looks like the page's content, and why.
    #[napi(readonly)]
    pub signals: Signals,
    /// What the conversion had to change or leave out, in the order it happened.
    #[napi(readonly)]
    pub warnings: Vec<Warning>,
    /// The estimated token count of the Markdown.
    #[napi(readonly)]
    pub token_count: Option<f64>,
    /// The method that counted the tokens (`estimate-v1`).
    #[napi(readonly)]
    pub tokenizer: Option<String>,
    /// Whether `maxTokens` cut the Markdown.
    #[napi(readonly)]
    pub truncated: bool,
    /// Where the converted HTML came from.
    #[napi(readonly)]
    pub source: Source,
}

impl From<converter::Conversion> for Conversion {
    fn from(result: converter::Conversion) -> Conversion {
        let metadata = result.metadata();
        let signals = result.signals();
        let source = result.source();
        Conversion {
            mode: result.mode().as_str().to_owned(),
            metadata: Metadata {
                title: metadata.title().map(str::to_owned),
                description: metadata.description().map(str::to_owned),
                language: metadata.language().map(str::to_owned),
                canonical_url: metadata.canonical_url().map(str::to_owned),
                url: metadata.url().map(str::to_owned),
                open_graph: metadata.open_graph().clone(),
                json_ld: metadata.json_ld().to_vec(),
            },
            signals: Signals {
                verdict: signals.verdict().as_str().to_owned(),
                refetch: signals.refetch(),
                visible_text_chars: signals.visible_text_chars() as f64,
                reasons: signals
                    .reasons()
                    .iter()
                    .map(|reason| Reason {
                        code: reason.code().to_owned(),
                        detail: reason.detail().to_owned(),
                    })
                    .collect(),
            },
            warnings: result
                .warnings()
                .iter()
                .map(|warning| Warning {
                    code: warning.code().as_str().to_owned(),
                    message: warning.message().to_owned(),
                    count: warning.count() as f64,
                })
                .collect(),
            token_count: result.token_count().map(|count| count as f64),
            tokenizer: result.tokenizer().map(str::to_owned),
            truncated: result.truncated(),
            source: Source {
                kind: source.kind().as_str().to_owned(),
                final_url: source.final_url().map(str::to_owned),
                request_id: source.request_id().map(str::to_owned),
                requests: f64::from(source.requests()),
            },
            markdown: result.into_markdown(),
        }
    }
}

/// What the page says about itself.
#[napi(object, use_nullable = true)]
pub struct Metadata {
    /// The page title.
    pub title: Option<String>,
    /// The page description.
    pub description: Option<String>,
    /// The page language, as declared.
    pub language: Option<String>,
    /// The canonical URL the page declares.
    pub canonical_url: Option<String>,
    /// The URL the conversion used as the page's address.
    pub url: Option<String>,
    /// Open Graph properties, each with its values in document order.
    #[napi(ts_type = "Record<string, string[]>")]
    pub open_graph: BTreeMap<String, Vec<String>>,
    /// The page's JSON-LD blocks, in document order.
    // As text: JavaScript's own `JSON.parse` reads each, so that its keys keep the page's order.
    #[napi(ts_type = "unknown[]")]
    pub json_ld: Vec<String>,
}

/// Whether the HTML looks like the page's content.
#[napi(object)]
pub struct Signals {
    /// What the HTML looks like.
    #[napi(
        ts_type = "'ok' | 'thin' | 'empty' | 'js_shell' | 'challenge' | 'access_denied' | 'rate_limited' | 'error_page'"
    )]
    pub verdict: String,
    /// Whether the verdict is one that fetching again can fix: `empty`, `js_shell`, `challenge`,
    /// `access_denied` or `rate_limited`.
    pub refetch: bool,
    /// How many characters of visible text the page has.
    pub visible_text_chars: f64,
    /// Why the verdict was reached.
    pub reasons: Vec<Reason>,
}

/// One piece of evidence for the verdict.
#[napi(object)]
pub struct Reason {
    /// What the evidence is, for example `'visible_text_chars'`.
    pub code: String,
    /// What was observed, for example `'140'`.
    pub detail: String,
}

/// Something the conversion noticed. `code` is stable; `message` may change.
#[napi(object)]
pub struct Warning {
    /// The stable code, for example `'relative_urls_unresolved'`.
    pub code: String,
    /// What happened, for people.
    pub message: String,
    /// How many times it happened.
    pub count: f64,
}

/// Where the converted HTML came from.
#[napi(object, use_nullable = true)]
pub struct Source {
    /// `'input'` (the HTML you passed) or `'oxylabs'` (fetched through the Oxylabs Web API).
    #[napi(ts_type = "'input' | 'oxylabs'")]
    pub kind: String,
    /// The page's URL after redirects, when it was fetched.
    pub final_url: Option<String>,
    /// The fetch's request id, for support.
    pub request_id: Option<String>,
    /// How many requests were sent.
    pub requests: f64,
}
