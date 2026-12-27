//! The conversion pipeline: parse, read the metadata, mark what is hidden, detect unusable
//! pages, select the main content (`llm` mode), build the Markdown, and collect the warnings of
//! every stage in the order they arise.

use std::sync::atomic::AtomicBool;

use crate::dom::{self, Dom};
use crate::markdown::{self, Built};
use crate::metadata::Extracted;
use crate::stop::Stop;
use crate::{
    Conversion, Mode, Options, Signals, Verdict, Warning, WarningCode, detect, extract, metadata,
    tokens, urls,
};

/// Parses, converts and renders; `warnings` holds those of earlier stages. `stop` is checked
/// between the passes, and while parsing.
pub(crate) fn convert_text<S: Stop>(
    html: &str,
    options: &Options,
    mut warnings: Vec<Warning>,
    stop: S,
) -> Result<Conversion, S::Halt> {
    let html = html.strip_prefix('\u{feff}').unwrap_or(html);
    let mut parsed = parse(html, options, &mut warnings, stop.flag());
    stop.check()?;
    let page_url = options.url().map(urls::without_credentials);
    let budget = urls::Budget::for_input(html.len());
    let base = urls::document_base(&parsed.dom, page_url.as_deref(), &budget);
    let resolver = urls::Resolver::new(base, budget);
    let extracted = read_metadata(&parsed.dom, &resolver, page_url.as_deref(), &mut warnings);
    stop.check()?;
    // Detection sees what both modes show, but for what a reader has yet to open; `llm` mode then
    // leaves out a little more.
    let hidden = markdown::mark_hidden(&mut parsed.dom);
    stop.check()?;
    let signals = detect::detect(
        &mut parsed.dom,
        extracted.document_title.as_deref(),
        options.http_status(),
        html.is_empty(),
        detect::is_fragment(html),
        extracted.metadata.declares(),
    );
    stop.check()?;
    if let Some(message) = unusable_message(&signals) {
        warnings.push(Warning::new(WarningCode::ContentUnusable, message, 1));
    }
    let built = render(
        &mut parsed.dom,
        &hidden,
        &extracted,
        &resolver,
        options,
        &mut warnings,
        stop,
    )?;
    push_build_warnings(
        &mut warnings,
        &built,
        parsed.flattened,
        options,
        resolver.budget_spent(),
    );
    let truncated = built.count.is_some_and(|count| count.truncated);
    // An empty result of a page with text says why; a page that is not its content has its
    // verdict to say so, and a budget too small for any of it its own warning.
    if options.mode() == Mode::Llm
        && built.markdown.is_empty()
        && !truncated
        && signals.visible_text_chars() > 0
        && matches!(signals.verdict(), Verdict::Ok | Verdict::Thin)
    {
        warnings.push(Warning::new(
            WarningCode::NoMainContent,
            message(WarningCode::NoMainContent).to_owned(),
            1,
        ));
    }
    let conversion = Conversion::new(
        options.mode(),
        built.markdown,
        extracted.metadata,
        signals,
        warnings,
    );
    Ok(conversion.with_tokens(tokens::TOKENIZER, truncated))
}

/// Parses the document and replays what scripts would show without running them.
fn parse(
    html: &str,
    options: &Options,
    warnings: &mut Vec<Warning>,
    stop: Option<&AtomicBool>,
) -> dom::Parsed {
    if let Some(message) = not_html(html) {
        warnings.push(Warning::new(
            WarningCode::InputNotHtml,
            message.to_owned(),
            1,
        ));
    }
    let mut parsed = dom::parse_until(html, options.max_depth(), stop);
    if crate::stop::requested(stop) {
        return parsed;
    }
    if parsed.node_limit_reached {
        warnings.push(Warning::new(
            WarningCode::NodeLimitReached,
            "the page makes far more elements, or far more attribute text, than its size allows on any real page, so it was converted only up to that point"
                .to_owned(),
            1,
        ));
    }
    parsed.dom.place_streamed_segments();
    parsed.dom.show_image_fallbacks();
    if parsed.dom.has_element("frameset") {
        warnings.push(Warning::new(
            WarningCode::FramesetIgnored,
            "the page is a frameset; the pages in its frames are not fetched, so convert each of them"
                .to_owned(),
            1,
        ));
    }
    parsed
}

/// The page's metadata.
fn read_metadata(
    dom: &Dom,
    resolver: &urls::Resolver,
    page_url: Option<&str>,
    warnings: &mut Vec<Warning>,
) -> Extracted {
    let extracted = metadata::extract(dom, resolver, page_url);
    if extracted.json_ld_invalid > 0 {
        warnings.push(Warning::new(
            WarningCode::JsonLdInvalid,
            "JSON-LD blocks that are not valid JSON were left out of the metadata".to_owned(),
            extracted.json_ld_invalid,
        ));
    }
    extracted
}

/// Selects the main content in `llm` mode and builds the Markdown. When the selection leaves
/// nothing of a page that has text, it is undone and the Markdown built again.
fn render<S: Stop>(
    dom: &mut Dom,
    hidden: &markdown::Hidden,
    extracted: &Extracted,
    resolver: &urls::Resolver,
    options: &Options,
    warnings: &mut Vec<Warning>,
    stop: S,
) -> Result<Built, S::Halt> {
    let llm = options.mode() == Mode::Llm;
    let mut extraction = if llm {
        Some(extract::extract(dom, hidden))
    } else {
        for &id in &hidden.opened {
            dom.unhide(id);
        }
        None
    };
    stop.check()?;
    // The header goes only on content (empty input gives empty output), which the renderer
    // decides; it counts toward the token budget.
    let header = if options.metadata_header() {
        let metadata = &extracted.metadata;
        markdown::front_matter(metadata.title(), metadata.description(), metadata.url())
    } else {
        String::new()
    };
    if !llm && options.max_tokens().is_some() {
        warnings.push(Warning::new(
            WarningCode::MaxTokensIgnored,
            message(WarningCode::MaxTokensIgnored).to_owned(),
            1,
        ));
    }
    // Both builds, and the metadata before them, share the resolving budget.
    let build = |dom: &Dom| {
        let settings = markdown::Settings {
            mode: options.mode(),
            links: options.links(),
            images: options.images(),
            header: header.clone(),
            max_tokens: options.max_tokens().filter(|_| llm),
        };
        markdown::build(dom, settings, resolver.clone())
    };
    let mut built = build(dom);
    stop.check()?;
    if let Some(extraction) = &mut extraction
        && built.markdown.is_empty()
        && !built.count.is_some_and(|count| count.truncated)
        && extraction.has_text
        && !extraction.fallback
    {
        extraction.undo(dom);
        built = build(dom);
    }
    if extraction.as_ref().is_some_and(|e| e.fallback) {
        warnings.push(Warning::new(
            WarningCode::ExtractionFallback,
            message(WarningCode::ExtractionFallback).to_owned(),
            1,
        ));
    }
    Ok(built)
}

/// The warnings of building the Markdown: a cut to the token budget, flattening (while parsing
/// and while nesting lists, one warning), and the rest in the order each first occurred.
/// `urls_budget_spent`: relative URLs were kept as written because the resolving budget ran
/// out, not because the base URL is unknown.
fn push_build_warnings(
    warnings: &mut Vec<Warning>,
    built: &Built,
    parse_flattened: u64,
    options: &Options,
    urls_budget_spent: bool,
) {
    if let Some(count) = built.count.filter(|count| count.truncated) {
        warnings.push(Warning::new(
            WarningCode::Truncated,
            format!(
                "the output was cut to fit max_tokens; the whole output has about {} tokens",
                count.total_tokens()
            ),
            1,
        ));
    }
    let lists_flattened = built
        .warnings
        .iter()
        .find(|(code, _)| *code == WarningCode::DepthLimitFlattened)
        .map_or(0, |&(_, count)| count);
    let flattened = parse_flattened.saturating_add(lists_flattened);
    if flattened > 0 {
        warnings.push(Warning::new(
            WarningCode::DepthLimitFlattened,
            format!(
                "content nested deeper than max_depth ({}), or lists, quotes or definition lists nested deeper than 32 levels, was flattened into its deepest kept level",
                options.max_depth()
            ),
            flattened,
        ));
    }
    for &(code, count) in &built.warnings {
        let message = match code {
            WarningCode::DepthLimitFlattened => continue,
            WarningCode::RelativeUrlsUnresolved if urls_budget_spent => RELATIVE_URLS_KEPT_FOR_SIZE,
            _ => message(code),
        };
        warnings.push(Warning::new(code, message.to_owned(), count));
    }
}

/// Why input with text but no HTML tag is not HTML, with a hint when it looks like a URL or a
/// file name.
fn not_html(html: &str) -> Option<&'static str> {
    let text = html.trim();
    let tag = |rest: &str| {
        rest.chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || matches!(ch, '/' | '!' | '?'))
    };
    if text.is_empty()
        || html
            .match_indices('<')
            .any(|(at, _)| tag(html.get(at + 1..).unwrap_or_default()))
    {
        return None;
    }
    let one_word = !text.contains(char::is_whitespace);
    let lower = text.to_ascii_lowercase();
    Some(
        if one_word && (lower.starts_with("http://") || lower.starts_with("https://")) {
            "the input is a URL, not HTML: fetch the page and pass its HTML (and the URL as url)"
        } else if one_word && (lower.ends_with(".html") || lower.ends_with(".htm")) {
            "the input looks like a file name, not HTML: read the file and pass its content"
        } else {
            "the input has no HTML tags, so it was converted as plain text"
        },
    )
}

/// The `content_unusable` message, for every verdict except `ok` and `thin`: what the HTML
/// looks like and the first reason; when the `refetch` flag is set, how to fetch the page
/// again.
fn unusable_message(signals: &Signals) -> Option<String> {
    let looks_like = match signals.verdict() {
        Verdict::Challenge => "the HTML looks like a verification or CAPTCHA page",
        Verdict::AccessDenied => "the HTML looks like an access-denied page",
        Verdict::RateLimited => "the HTML looks like a rate-limit page",
        Verdict::JsShell => "the HTML looks like a JavaScript app shell without content",
        Verdict::Empty => "the HTML looks like an empty page",
        Verdict::ErrorPage => "the HTML looks like an error page",
        Verdict::Ok | Verdict::Thin => return None,
    };
    let reason = signals
        .reasons()
        .first()
        .map(|reason| match reason.code() {
            "visible_text_chars" => format!(" ({} characters of visible text)", reason.detail()),
            "http_status" => format!(" (HTTP status {})", reason.detail()),
            "script_count" => format!(" ({} scripts)", reason.detail()),
            _ => format!(" ({})", reason.detail()),
        })
        .unwrap_or_default();
    let mut message = format!("{looks_like}{reason}");
    if signals.refetch() {
        message.push_str("; fetch the page again, for example through the Oxylabs Web API");
    }
    Some(message)
}

/// The `relative_urls_unresolved` message when the page has a base URL, but resolving every URL
/// against it would have been too much work.
pub(crate) const RELATIVE_URLS_KEPT_FOR_SIZE: &str =
    "relative URLs were kept as written: making them absolute would have made the output too large";

/// The message of a warning raised while building the Markdown.
fn message(code: WarningCode) -> &'static str {
    match code {
        WarningCode::RelativeUrlsUnresolved => {
            "relative URLs were kept as written because the base URL is unknown; pass url to resolve them"
        }
        WarningCode::UnsafeUrlRemoved => {
            "links and images with a scheme they may not have (such as javascript:) were replaced by their text"
        }
        WarningCode::DataUriOmitted => {
            "images with data: sources were replaced by their alt text, as the data can be very large"
        }
        WarningCode::NestedLinkFlattened => "links inside other links were replaced by their text",
        WarningCode::ListNumberOutOfRange => {
            "ordered lists with a number below 0 or above 999999999 were written as unordered lists"
        }
        WarningCode::TableSimplified => {
            "tables with merged cells, tables inside, code of several lines in a cell, or rows of very different lengths were written as HTML tables, which pipe tables cannot show well"
        }
        WarningCode::MaxTokensIgnored => {
            "max_tokens applies only in llm mode; full output is never cut"
        }
        WarningCode::ExtractionFallback => {
            "the main content could not be told apart, so the whole page was kept, without its menus, headers, footers and other boilerplate"
        }
        WarningCode::NoMainContent => {
            "llm mode kept nothing: all of the page's text is in menus, page headers and footers, or other parts it leaves out; full mode keeps them"
        }
        WarningCode::InvalidBytesReplaced
        | WarningCode::DepthLimitFlattened
        | WarningCode::NodeLimitReached
        | WarningCode::InputNotHtml
        | WarningCode::FramesetIgnored
        | WarningCode::JsonLdInvalid
        | WarningCode::ContentUnusable
        | WarningCode::Truncated
        // Added by the code that fetches pages, never by the conversion.
        | WarningCode::FallbackNotConfigured
        | WarningCode::FallbackNoUrl
        | WarningCode::FetchedViaOxylabs
        | WarningCode::FallbackFailed => "",
    }
}
