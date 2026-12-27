namespace Oxylabs.HtmlToMarkdownConverter;

/// <summary>
/// Options controlling page fetching and refetching through the Oxylabs Web API.
/// Any property left <see langword="null"/> uses the converter's default.
/// </summary>
public sealed record FetchOptions
{
    /// <summary>
    /// Gets whether to refetch <see cref="ConvertOptions.Url"/> through the Oxylabs Web API
    /// when the supplied HTML is empty, a JavaScript shell, or a blocked or rate-limited page.
    /// Defaults to <see langword="false"/>; ignored by <see cref="HtmlConverter.ConvertUrl"/>.
    /// </summary>
    public bool? Refetch { get; init; }

    /// <summary>
    /// Gets whether to render JavaScript on every fetch request (<see langword="true"/>),
    /// never (<see langword="false"/>), or automatically when needed (<see langword="null"/>).
    /// </summary>
    public bool? JsRender { get; init; }

    /// <summary>
    /// Gets the two-letter ISO country code to fetch from (for example <c>"DE"</c>).
    /// </summary>
    public string? Location { get; init; }

    /// <summary>
    /// Gets the maximum number of paid API requests per call, retries included (1 to 3; default 3).
    /// </summary>
    public int? MaxRequests { get; init; }
}
