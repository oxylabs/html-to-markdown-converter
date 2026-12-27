namespace Oxylabs.HtmlToMarkdownConverter;

/// <summary>
/// Controls what a conversion keeps from the HTML document.
/// </summary>
public enum Mode
{
    /// <summary>
    /// Keeps only the main content, suited for language models, RAG pipelines, and agents.
    /// This is the default mode.
    /// </summary>
    Llm = 0,

    /// <summary>
    /// Converts the whole page, including navigation, sidebars, and footers.
    /// </summary>
    Full = 1,
}

/// <summary>
/// Controls how links are written in Markdown output.
/// </summary>
public enum LinkMode
{
    /// <summary>
    /// Keeps every link as written. Default in <see cref="Mode.Full"/> mode.
    /// </summary>
    Keep = 0,

    /// <summary>
    /// Removes tracking query parameters (such as <c>utm_source</c> and <c>fbclid</c>) and
    /// writes in-page links as plain text. Default in <see cref="Mode.Llm"/> mode.
    /// </summary>
    Clean = 1,

    /// <summary>
    /// Writes every link as its text without a URL.
    /// </summary>
    Text = 2,
}

/// <summary>
/// Controls how images are written in Markdown output.
/// </summary>
public enum ImageMode
{
    /// <summary>
    /// Keeps every image. Default in <see cref="Mode.Full"/> mode.
    /// </summary>
    Keep = 0,

    /// <summary>
    /// Keeps images that have alt text and omits the rest.
    /// </summary>
    WithAlt = 1,

    /// <summary>
    /// Writes each image's alt text as plain text and omits images without alt text.
    /// Default in <see cref="Mode.Llm"/> mode.
    /// </summary>
    Alt = 2,

    /// <summary>
    /// Omits all images.
    /// </summary>
    Drop = 3,
}

/// <summary>
/// Options controlling HTML-to-Markdown conversion. Any property left <see langword="null"/>
/// uses the default for the active <see cref="Mode"/>.
/// </summary>
public sealed record ConvertOptions
{
    /// <summary>
    /// Gets the conversion mode (<see cref="Mode.Llm"/> by default).
    /// </summary>
    public Mode? Mode { get; init; }

    /// <summary>
    /// Gets the page's absolute <c>http</c> or <c>https</c> URL, used to resolve relative
    /// links and as the target URL when <see cref="FetchOptions.Refetch"/> is enabled.
    /// </summary>
    public string? Url { get; init; }

    /// <summary>
    /// Gets the character encoding of byte input (a WHATWG label such as <c>"windows-1251"</c>).
    /// Overrides the document's own encoding declaration.
    /// </summary>
    public string? Charset { get; init; }

    /// <summary>
    /// Gets the HTTP status code received when fetching the HTML (100 to 599), used as evidence
    /// when classifying blocked and error pages.
    /// </summary>
    public int? HttpStatus { get; init; }

    /// <summary>
    /// Gets how links are handled in Markdown output.
    /// </summary>
    public LinkMode? Links { get; init; }

    /// <summary>
    /// Gets how images are handled in Markdown output.
    /// </summary>
    public ImageMode? Images { get; init; }

    /// <summary>
    /// Gets whether the Markdown starts with YAML front matter containing title, description,
    /// and source URL (default: <see langword="true"/> in <see cref="Mode.Llm"/>,
    /// <see langword="false"/> in <see cref="Mode.Full"/>).
    /// </summary>
    public bool? MetadataHeader { get; init; }

    /// <summary>
    /// Gets the maximum number of tokens in <see cref="Mode.Llm"/> output (at least 1).
    /// Output in <see cref="Mode.Full"/> mode is never truncated.
    /// </summary>
    public long? MaxTokens { get; init; }

    /// <summary>
    /// Gets the maximum accepted input size in bytes (1 to 1,073,741,824; default 33,554,432).
    /// </summary>
    public long? MaxInputBytes { get; init; }

    /// <summary>
    /// Gets the deepest element nesting preserved as structure (1 to 1024; default 512).
    /// Deeper content is flattened.
    /// </summary>
    public int? MaxDepth { get; init; }
}
