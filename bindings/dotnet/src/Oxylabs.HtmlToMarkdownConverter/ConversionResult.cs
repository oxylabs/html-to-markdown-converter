using System.Text.Json;
using Oxylabs.HtmlToMarkdownConverter.Native;

namespace Oxylabs.HtmlToMarkdownConverter;

/// <summary>
/// Classification of whether the converted HTML contains the page's actual content.
/// </summary>
public enum Verdict
{
    /// <summary>The page's content.</summary>
    Ok = 0,

    /// <summary>Content, but very little of it.</summary>
    Thin = 1,

    /// <summary>No visible content.</summary>
    Empty = 2,

    /// <summary>A JavaScript application shell without rendered content.</summary>
    JsShell = 3,

    /// <summary>A verification or CAPTCHA page shown instead of the content.</summary>
    Challenge = 4,

    /// <summary>An access-denied page.</summary>
    AccessDenied = 5,

    /// <summary>A rate-limit page.</summary>
    RateLimited = 6,

    /// <summary>An error page such as HTTP 404 or 500.</summary>
    ErrorPage = 7,
}

/// <summary>
/// Indicates where the converted HTML came from.
/// </summary>
public enum SourceKind
{
    /// <summary>The HTML supplied by the caller.</summary>
    Input = 0,

    /// <summary>The HTML fetched through the Oxylabs Web API.</summary>
    Oxylabs = 1,
}

/// <summary>
/// The result of converting an HTML document to Markdown.
/// <see cref="ToString"/> returns <see cref="Markdown"/>.
/// </summary>
public sealed class ConversionResult
{
    // The native result, kept for ToJson and freed when this result is collected.
    private readonly SafeHtmResultHandle _handle;
    private string? _json;

    internal ConversionResult(
        int schemaVersion,
        string markdown,
        Mode mode,
        PageMetadata metadata,
        PageSignals signals,
        IReadOnlyList<ConversionWarning> warnings,
        long? tokenCount,
        string? tokenizer,
        bool truncated,
        ConversionSource source,
        SafeHtmResultHandle handle)
    {
        SchemaVersion = schemaVersion;
        Markdown = markdown;
        Mode = mode;
        Metadata = metadata;
        Signals = signals;
        Warnings = warnings;
        TokenCount = tokenCount;
        Tokenizer = tokenizer;
        Truncated = truncated;
        Source = source;
        _handle = handle;
    }

    /// <summary>
    /// Gets the schema version of the canonical result representation.
    /// </summary>
    public int SchemaVersion { get; }

    /// <summary>
    /// Gets the converted Markdown text (UTF-8, LF line endings, no NUL characters).
    /// </summary>
    public string Markdown { get; }

    /// <summary>
    /// Gets the mode the conversion ran in.
    /// </summary>
    public Mode Mode { get; }

    /// <summary>
    /// Gets metadata extracted from the HTML document.
    /// </summary>
    public PageMetadata Metadata { get; }

    /// <summary>
    /// Gets quality and block-detection signals for the HTML document.
    /// </summary>
    public PageSignals Signals { get; }

    /// <summary>
    /// Gets the warnings emitted during conversion, in the order they occurred.
    /// </summary>
    public IReadOnlyList<ConversionWarning> Warnings { get; }

    /// <summary>
    /// Gets the estimated token count of <see cref="Markdown"/>, when tokens were counted.
    /// </summary>
    public long? TokenCount { get; }

    /// <summary>
    /// Gets the name of the method that produced <see cref="TokenCount"/>, when tokens were counted.
    /// </summary>
    public string? Tokenizer { get; }

    /// <summary>
    /// Gets a value indicating whether <see cref="Markdown"/> was cut to fit
    /// <see cref="ConvertOptions.MaxTokens"/>.
    /// </summary>
    public bool Truncated { get; }

    /// <summary>
    /// Gets information about where the converted HTML came from.
    /// </summary>
    public ConversionSource Source { get; }

    /// <summary>
    /// Returns <see cref="Markdown"/>.
    /// </summary>
    /// <returns>The converted Markdown text.</returns>
    public override string ToString() => Markdown;

    /// <summary>
    /// Returns the result in its canonical JSON representation, identical across all language bindings.
    /// </summary>
    /// <remarks>The native library writes it on the first call; later calls return the same string.</remarks>
    /// <returns>The canonical JSON string.</returns>
    public string ToJson()
    {
        string? json = Volatile.Read(ref _json);
        if (json is not null)
        {
            return json;
        }

        json = NativeView.Json(_handle);
        return Interlocked.CompareExchange(ref _json, json, null) ?? json;
    }
}

/// <summary>
/// Metadata extracted from the HTML document.
/// </summary>
public sealed class PageMetadata
{
    internal PageMetadata(
        string? title,
        string? description,
        string? language,
        string? canonicalUrl,
        string? url,
        IReadOnlyDictionary<string, IReadOnlyList<string>> openGraph,
        IReadOnlyList<JsonElement> jsonLd)
    {
        Title = title;
        Description = description;
        Language = language;
        CanonicalUrl = canonicalUrl;
        Url = url;
        OpenGraph = openGraph;
        JsonLd = jsonLd;
    }

    /// <summary>
    /// Gets the page title (from <c>&lt;title&gt;</c>, Open Graph, Twitter Card, or first <c>&lt;h1&gt;</c>).
    /// </summary>
    public string? Title { get; }

    /// <summary>
    /// Gets the page description (from meta description, Open Graph, Twitter Card, or JSON-LD).
    /// </summary>
    public string? Description { get; }

    /// <summary>
    /// Gets the declared document language (from <c>&lt;html lang&gt;</c> or <c>content-language</c>).
    /// </summary>
    public string? Language { get; }

    /// <summary>
    /// Gets the resolved <c>&lt;link rel="canonical"&gt;</c> URL, if present.
    /// </summary>
    public string? CanonicalUrl { get; }

    /// <summary>
    /// Gets the URL used as the page's address during conversion, if any.
    /// </summary>
    public string? Url { get; }

    /// <summary>
    /// Gets Open Graph properties (<c>og:</c>, <c>article:</c>, <c>book:</c>, <c>profile:</c>,
    /// <c>music:</c>, <c>video:</c>), each mapped to its values in document order.
    /// </summary>
    public IReadOnlyDictionary<string, IReadOnlyList<string>> OpenGraph { get; }

    /// <summary>
    /// Gets the valid JSON-LD blocks found in the document, in document order, with their
    /// original JSON structure preserved. Use <see cref="JsonElement.GetRawText"/> for raw JSON text.
    /// </summary>
    public IReadOnlyList<JsonElement> JsonLd { get; }
}

/// <summary>
/// Content-quality and block-detection signals for an HTML document.
/// </summary>
public sealed class PageSignals
{
    internal PageSignals(
        Verdict verdict,
        bool refetch,
        long visibleTextChars,
        IReadOnlyList<SignalReason> reasons)
    {
        Verdict = verdict;
        Refetch = refetch;
        VisibleTextChars = visibleTextChars;
        Reasons = reasons;
    }

    /// <summary>
    /// Gets the overall classification of the HTML document.
    /// </summary>
    public Verdict Verdict { get; }

    /// <summary>
    /// Gets a value indicating whether fetching the page again may recover its content
    /// (<see langword="true"/> for <see cref="Verdict.Empty"/>, <see cref="Verdict.JsShell"/>,
    /// <see cref="Verdict.Challenge"/>, <see cref="Verdict.AccessDenied"/>, and
    /// <see cref="Verdict.RateLimited"/>).
    /// </summary>
    public bool Refetch { get; }

    /// <summary>
    /// Gets the number of visible text characters in the document.
    /// </summary>
    public long VisibleTextChars { get; }

    /// <summary>
    /// Gets the evidence items supporting <see cref="Verdict"/>.
    /// </summary>
    public IReadOnlyList<SignalReason> Reasons { get; }
}

/// <summary>
/// One piece of evidence supporting a <see cref="PageSignals.Verdict"/>.
/// </summary>
/// <param name="Code">The stable reason code (for example <c>"http_status"</c>).</param>
/// <param name="Detail">The evidence value or description.</param>
public sealed record SignalReason(string Code, string Detail);

/// <summary>
/// A non-fatal condition noticed during conversion.
/// </summary>
/// <param name="Code">The stable warning code (for example <c>"truncated"</c>).</param>
/// <param name="Message">A human-readable summary of what happened; wording may change.</param>
/// <param name="Count">How many times the condition occurred.</param>
public sealed record ConversionWarning(string Code, string Message, long Count);

/// <summary>
/// Describes where the converted HTML came from.
/// </summary>
/// <param name="Kind">Whether the HTML was supplied directly or fetched through Oxylabs.</param>
/// <param name="FinalUrl">The final URL after redirects, when fetched.</param>
/// <param name="RequestId">The Oxylabs Web API request identifier, when fetched.</param>
/// <param name="Requests">The number of fetch requests made (0 when not fetched).</param>
public sealed record ConversionSource(
    SourceKind Kind,
    string? FinalUrl,
    string? RequestId,
    int Requests);
