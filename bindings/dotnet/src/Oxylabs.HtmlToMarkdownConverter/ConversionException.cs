namespace Oxylabs.HtmlToMarkdownConverter;

/// <summary>
/// Stable error categories returned by the HTML-to-Markdown converter.
/// </summary>
public enum ErrorCode
{
    /// <summary>An option, fetch setting, environment setting, or API key is invalid (<c>"invalid_option"</c>).</summary>
    InvalidOption = 1,

    /// <summary>The HTML input exceeds <see cref="ConvertOptions.MaxInputBytes"/> (<c>"input_too_large"</c>).</summary>
    InputTooLarge = 2,

    /// <summary>The target URL was refused before making any request (<c>"invalid_url"</c>).</summary>
    InvalidUrl = 3,

    /// <summary>The Oxylabs Web API returned an HTTP error response (<c>"oxylabs_api_error"</c>).</summary>
    OxylabsApiError = 4,

    /// <summary>The Oxylabs Web API did not respond within the timeout (<c>"oxylabs_timeout"</c>).</summary>
    OxylabsTimeout = 5,

    /// <summary>The Oxylabs Web API could not be reached (<c>"network_error"</c>).</summary>
    NetworkError = 6,

    /// <summary>No Oxylabs Web API key is configured (<c>"fallback_not_configured"</c>).</summary>
    FallbackNotConfigured = 7,

    /// <summary>The per-process Oxylabs request rate limit was reached (<c>"request_limit_reached"</c>).</summary>
    RequestLimitReached = 8,

    /// <summary>An unexpected internal error occurred in the converter (<c>"internal_error"</c>).</summary>
    InternalError = 9,

    /// <summary>An invalid low-level argument was passed to the native interface (<c>"invalid_argument"</c>).</summary>
    InvalidArgument = 10,

    /// <summary>
    /// The input is binary data, not HTML, such as a page saved still compressed, an image or a PDF;
    /// nothing was converted (<c>"binary_input"</c>).
    /// </summary>
    BinaryInput = 11,
}

/// <summary>
/// Exception thrown when a conversion or fetch cannot run or fails.
/// </summary>
public sealed class ConversionException : Exception
{
    /// <summary>
    /// Initializes a new instance of the <see cref="ConversionException"/> class.
    /// </summary>
    /// <param name="errorCode">The typed error category.</param>
    /// <param name="code">The stable snake_case error code string.</param>
    /// <param name="message">The human-readable error message.</param>
    /// <param name="httpStatus">The HTTP status code returned by the Oxylabs Web API, if any.</param>
    /// <param name="innerException">The underlying exception, if any.</param>
    public ConversionException(
        ErrorCode errorCode,
        string code,
        string message,
        int? httpStatus = null,
        Exception? innerException = null)
        : base(message, innerException)
    {
        ArgumentNullException.ThrowIfNull(code);
        ErrorCode = errorCode;
        Code = code;
        HttpStatus = httpStatus;
    }

    /// <summary>
    /// Initializes a new instance of the <see cref="ConversionException"/> class using the
    /// canonical string code for <paramref name="errorCode"/>.
    /// </summary>
    /// <param name="errorCode">The typed error category.</param>
    /// <param name="message">The human-readable error message.</param>
    /// <param name="httpStatus">The HTTP status code returned by the Oxylabs Web API, if any.</param>
    /// <param name="innerException">The underlying exception, if any.</param>
    public ConversionException(
        ErrorCode errorCode,
        string message,
        int? httpStatus = null,
        Exception? innerException = null)
        : this(errorCode, ToStableCode(errorCode), message, httpStatus, innerException)
    {
    }

    /// <summary>
    /// Gets the typed error category.
    /// </summary>
    public ErrorCode ErrorCode { get; }

    /// <summary>
    /// Gets the stable error code string (for example <c>"input_too_large"</c>).
    /// </summary>
    public string Code { get; }

    /// <summary>
    /// Gets the HTTP status code returned by the Oxylabs Web API for
    /// <see cref="ErrorCode.OxylabsApiError"/>, or <see langword="null"/> for other errors.
    /// </summary>
    public int? HttpStatus { get; }

    internal static ErrorCode FromNativeStatus(int status) => status switch
    {
        1 => ErrorCode.InvalidOption,
        2 => ErrorCode.InputTooLarge,
        3 => ErrorCode.InvalidUrl,
        4 => ErrorCode.OxylabsApiError,
        5 => ErrorCode.OxylabsTimeout,
        6 => ErrorCode.NetworkError,
        7 => ErrorCode.FallbackNotConfigured,
        8 => ErrorCode.RequestLimitReached,
        9 => ErrorCode.InternalError,
        10 => ErrorCode.InvalidArgument,
        11 => ErrorCode.BinaryInput,
        _ => ErrorCode.InternalError,
    };

    internal static string ToStableCode(ErrorCode errorCode) => errorCode switch
    {
        ErrorCode.InvalidOption => "invalid_option",
        ErrorCode.InputTooLarge => "input_too_large",
        ErrorCode.InvalidUrl => "invalid_url",
        ErrorCode.OxylabsApiError => "oxylabs_api_error",
        ErrorCode.OxylabsTimeout => "oxylabs_timeout",
        ErrorCode.NetworkError => "network_error",
        ErrorCode.FallbackNotConfigured => "fallback_not_configured",
        ErrorCode.RequestLimitReached => "request_limit_reached",
        ErrorCode.InternalError => "internal_error",
        ErrorCode.InvalidArgument => "invalid_argument",
        ErrorCode.BinaryInput => "binary_input",
        _ => "internal_error",
    };
}
