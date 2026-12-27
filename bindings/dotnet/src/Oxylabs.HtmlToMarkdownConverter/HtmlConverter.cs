using System.Buffers;
using System.Text;
using System.Text.Unicode;
using Oxylabs.HtmlToMarkdownConverter.Native;

namespace Oxylabs.HtmlToMarkdownConverter;

/// <summary>
/// Converts HTML documents and URLs to Markdown.
/// All methods are thread-safe and synchronous.
/// </summary>
public static class HtmlConverter
{
    internal enum EntryKind
    {
        Text,
        Bytes,
        Url,
    }

    /// <summary>
    /// Converts HTML text to Markdown.
    /// </summary>
    /// <remarks>
    /// Broken HTML is never an error. Lone UTF-16 surrogates in <paramref name="html"/> are
    /// replaced with U+FFFD as <see cref="Encoding.UTF8"/> encodes the text.
    /// When <see cref="FetchOptions.Refetch"/> is <see langword="true"/> and
    /// <see cref="ConvertOptions.Url"/> is set, blocked or empty pages are refetched through the
    /// Oxylabs Web API (paid requests); a failed refetch produces a warning rather than an exception.
    /// </remarks>
    /// <param name="html">The HTML document text.</param>
    /// <param name="options">Conversion options, or <see langword="null"/> for defaults.</param>
    /// <param name="fetch">Refetch fallback options, or <see langword="null"/> to disable refetching.</param>
    /// <param name="apiKey">
    /// Optional Oxylabs Web API key. When <see langword="null"/>, the key is read from
    /// <c>OXYLABS_WEB_API_KEY</c> (or a <c>.env</c> file) only if a refetch is needed.
    /// </param>
    /// <returns>The conversion result, including Markdown, metadata, signals, and warnings.</returns>
    /// <exception cref="ArgumentNullException"><paramref name="html"/> is <see langword="null"/>.</exception>
    /// <exception cref="ConversionException">
    /// An option or API key is invalid (<see cref="ErrorCode.InvalidOption"/>), the input
    /// exceeds <see cref="ConvertOptions.MaxInputBytes"/> (<see cref="ErrorCode.InputTooLarge"/>),
    /// or it is binary data, not HTML (<see cref="ErrorCode.BinaryInput"/>).
    /// </exception>
    /// <exception cref="DllNotFoundException">The native library cannot be loaded.</exception>
    /// <exception cref="InvalidOperationException">The native library is of another version.</exception>
    public static ConversionResult Convert(
        string html,
        ConvertOptions? options = null,
        FetchOptions? fetch = null,
        string? apiKey = null)
    {
        ArgumentNullException.ThrowIfNull(html);
        return InvokeString(EntryKind.Text, html, options, fetch, apiKey);
    }

    /// <summary>
    /// Converts HTML bytes in any encoding to Markdown.
    /// </summary>
    /// <remarks>
    /// The encoding is detected from the document unless overridden by
    /// <see cref="ConvertOptions.Charset"/>. Broken HTML and invalid byte sequences are never errors.
    /// </remarks>
    /// <param name="html">The raw HTML bytes.</param>
    /// <param name="options">Conversion options, or <see langword="null"/> for defaults.</param>
    /// <param name="fetch">Refetch fallback options, or <see langword="null"/> to disable refetching.</param>
    /// <param name="apiKey">
    /// Optional Oxylabs Web API key. When <see langword="null"/>, the key is read from
    /// <c>OXYLABS_WEB_API_KEY</c> (or a <c>.env</c> file) only if a refetch is needed.
    /// </param>
    /// <returns>The conversion result, including Markdown, metadata, signals, and warnings.</returns>
    /// <exception cref="ConversionException">
    /// An option or API key is invalid (<see cref="ErrorCode.InvalidOption"/>), the input
    /// exceeds <see cref="ConvertOptions.MaxInputBytes"/> (<see cref="ErrorCode.InputTooLarge"/>),
    /// or it is binary data, not HTML (<see cref="ErrorCode.BinaryInput"/>).
    /// </exception>
    /// <exception cref="DllNotFoundException">The native library cannot be loaded.</exception>
    /// <exception cref="InvalidOperationException">The native library is of another version.</exception>
    public static ConversionResult ConvertBytes(
        ReadOnlySpan<byte> html,
        ConvertOptions? options = null,
        FetchOptions? fetch = null,
        string? apiKey = null)
    {
        return InvokeCore(EntryKind.Bytes, html, options, fetch, apiKey);
    }

    /// <summary>
    /// Fetches a URL through the Oxylabs Web API and converts the resulting HTML to Markdown.
    /// </summary>
    /// <remarks>
    /// Each call makes 1 to <see cref="FetchOptions.MaxRequests"/> (default 3) paid API requests.
    /// No request is sent if <paramref name="url"/> or any option is invalid, or if no API key is configured.
    /// <see cref="ConvertOptions.Url"/> and <see cref="ConvertOptions.HttpStatus"/> are checked, but the
    /// fetched page's URL and status are used; <see cref="FetchOptions.Refetch"/> is ignored, and
    /// <see cref="ConvertOptions.Charset"/> applies to the fetched page.
    /// </remarks>
    /// <param name="url">The absolute <c>http</c> or <c>https</c> URL to fetch and convert.</param>
    /// <param name="options">Conversion options, or <see langword="null"/> for defaults.</param>
    /// <param name="fetch">Fetch options, or <see langword="null"/> for defaults.</param>
    /// <param name="apiKey">
    /// Optional Oxylabs Web API key. When <see langword="null"/>, the key is read from
    /// <c>OXYLABS_WEB_API_KEY</c> (or a <c>.env</c> file).
    /// </param>
    /// <returns>The conversion result, including Markdown, metadata, signals, and warnings.</returns>
    /// <exception cref="ArgumentNullException"><paramref name="url"/> is <see langword="null"/>.</exception>
    /// <exception cref="ConversionException">
    /// The URL is invalid, no API key is configured, an option is invalid, or fetching fails.
    /// </exception>
    /// <exception cref="DllNotFoundException">The native library cannot be loaded.</exception>
    /// <exception cref="InvalidOperationException">The native library is of another version.</exception>
    public static ConversionResult ConvertUrl(
        string url,
        ConvertOptions? options = null,
        FetchOptions? fetch = null,
        string? apiKey = null)
    {
        ArgumentNullException.ThrowIfNull(url);
        return InvokeString(EntryKind.Url, url, options, fetch, apiKey);
    }

    // Count bytes first above 64M chars so >2 GiB inputs fail before renting.
    private const int SinglePassMaxChars = 64 * 1024 * 1024;

    private static ConversionResult InvokeString(
        EntryKind kind,
        string input,
        ConvertOptions? options,
        FetchOptions? fetch,
        string? apiKey)
    {
        if (kind == EntryKind.Url)
        {
            NativeJson.CheckText(input, "url", ErrorCode.InvalidUrl);
        }

        if (input.Length == 0)
        {
            return InvokeCore(kind, ReadOnlySpan<byte>.Empty, options, fetch, apiKey);
        }

        bool clearBuffer = kind == EntryKind.Url;
        byte[] rented = EncodeUtf8ToPooledBuffer(input, clearBuffer, out int bytesWritten);
        try
        {
            return InvokeCore(kind, rented.AsSpan(0, bytesWritten), options, fetch, apiKey);
        }
        finally
        {
            // A URL may hold a password: it does not stay in the shared pool.
            ArrayPool<byte>.Shared.Return(rented, clearArray: clearBuffer);
        }
    }

    internal static byte[] EncodeUtf8ToPooledBuffer(
        ReadOnlySpan<char> input,
        bool clearOnReturn,
        out int bytesWritten)
    {
        if (input.Length > SinglePassMaxChars)
        {
            int byteCount;
            try
            {
                byteCount = Encoding.UTF8.GetByteCount(input);
            }
            catch (ArgumentException e)
            {
                throw TooLarge(e);
            }

            if (byteCount > Array.MaxLength)
            {
                throw TooLarge(null);
            }

            byte[] exact = ArrayPool<byte>.Shared.Rent(byteCount);
            bytesWritten = Encoding.UTF8.GetBytes(input, exact);
            return exact;
        }

        // Every UTF-16 code unit encodes to at least 1 UTF-8 byte, so Rent(input.Length) never
        // over-allocates beyond GetByteCount.
        byte[] rented = ArrayPool<byte>.Shared.Rent(input.Length);
        try
        {
            if (Utf8.FromUtf16(input, rented, out int charsRead, out int written) == OperationStatus.Done)
            {
                bytesWritten = written;
                return rented;
            }

            ReadOnlySpan<char> remaining = input[charsRead..];
            byte[] larger = ArrayPool<byte>.Shared.Rent(written + Encoding.UTF8.GetByteCount(remaining));
            rented.AsSpan(0, written).CopyTo(larger);
            ArrayPool<byte>.Shared.Return(rented, clearArray: clearOnReturn);
            rented = larger;

            Utf8.FromUtf16(remaining, rented.AsSpan(written), out _, out int tailWritten);
            bytesWritten = written + tailWritten;
            return rented;
        }
        catch
        {
            ArrayPool<byte>.Shared.Return(rented, clearArray: clearOnReturn);
            throw;
        }
    }

    private static ConversionException TooLarge(Exception? inner) => new(
        ErrorCode.InputTooLarge,
        "the input is more than 2 GiB as UTF-8, more than max_input_bytes allows; pass less input",
        innerException: inner);

    private static ConversionResult InvokeCore(
        EntryKind kind,
        ReadOnlySpan<byte> input,
        ConvertOptions? options,
        FetchOptions? fetch,
        string? apiKey)
    {
        byte[]? optionsBytes = NativeJson.SerializeOptions(options);
        byte[]? fallbackBytes = NativeJson.SerializeFallback(fetch);
        ReadOnlySpan<byte> optionsSpan = optionsBytes is null ? ReadOnlySpan<byte>.Empty : optionsBytes;
        ReadOnlySpan<byte> fallbackSpan = fallbackBytes is null ? NativeJson.DefaultFallbackJson : fallbackBytes;

        return InvokeRaw(kind, input, optionsSpan, fallbackSpan, apiKey);
    }

    internal static unsafe ConversionResult InvokeRaw(
        EntryKind kind,
        ReadOnlySpan<byte> input,
        ReadOnlySpan<byte> optionsJson,
        ReadOnlySpan<byte> fallbackJson,
        string? apiKey)
    {
        NativeMethods.EnsureInitialized();

        if (apiKey is not null)
        {
            NativeJson.CheckText(apiKey, "apiKey");
        }

        byte[]? keyBytes = apiKey is null ? null : Encoding.UTF8.GetBytes(apiKey);
        byte emptyKeySentinel = 0;
        SafeHtmResultHandle handle;

        fixed (byte* inputPtr = input)
        fixed (byte* optionsPtr = optionsJson)
        fixed (byte* fallbackPtr = fallbackJson)
        fixed (byte* keyFixed = keyBytes)
        {
            // Preserve the distinction between NULL (use environment) and non-NULL len 0 (empty explicit key).
            byte* keyPtr = apiKey is null
                ? null
                : (keyFixed is not null ? keyFixed : &emptyKeySentinel);
            nuint keyLen = keyBytes is null ? 0 : (nuint)keyBytes.Length;

            handle = kind switch
            {
                EntryKind.Text => NativeMethods.Convert(
                    inputPtr, (nuint)input.Length,
                    optionsPtr, (nuint)optionsJson.Length,
                    fallbackPtr, (nuint)fallbackJson.Length,
                    keyPtr, keyLen),
                EntryKind.Bytes => NativeMethods.ConvertBytes(
                    inputPtr, (nuint)input.Length,
                    optionsPtr, (nuint)optionsJson.Length,
                    fallbackPtr, (nuint)fallbackJson.Length,
                    keyPtr, keyLen),
                EntryKind.Url => NativeMethods.ConvertUrl(
                    inputPtr, (nuint)input.Length,
                    optionsPtr, (nuint)optionsJson.Length,
                    fallbackPtr, (nuint)fallbackJson.Length,
                    keyPtr, keyLen),
                _ => throw new ArgumentOutOfRangeException(nameof(kind)),
            };
        }

        bool kept = false;
        try
        {
            ConversionResult result = DecodeHandle(handle);
            kept = true;
            return result;
        }
        finally
        {
            // A result keeps its handle; an error frees it now.
            if (!kept)
            {
                handle.Dispose();
            }
        }
    }

    internal static unsafe ConversionResult DecodeHandle(SafeHtmResultHandle handle)
    {
        if (handle.IsInvalid)
        {
            throw new ConversionException(
                ErrorCode.InternalError,
                "The native converter returned a null result handle.");
        }

        int status = NativeMethods.ResultStatus(handle);
        if (status == NativeMethods.StatusOk)
        {
            return NativeView.ToResult(handle);
        }

        ErrorCode errorCode = ConversionException.FromNativeStatus(status);
        string? codeStr = ReadNativeString(handle, &NativeMethods.ResultErrorCode);
        string? message = ReadNativeString(handle, &NativeMethods.ResultErrorMessage);
        int rawHttpStatus = NativeMethods.ResultHttpStatus(handle);
        int? httpStatus = rawHttpStatus > 0 ? rawHttpStatus : null;

        throw new ConversionException(
            errorCode,
            codeStr ?? ConversionException.ToStableCode(errorCode),
            message ?? "Conversion failed.",
            httpStatus);
    }

    private static unsafe string? ReadNativeString(
        SafeHtmResultHandle handle,
        delegate*<SafeHtmResultHandle, out nuint, byte*> accessor)
    {
        bool addedRef = false;
        try
        {
            handle.DangerousAddRef(ref addedRef);
            byte* ptr = accessor(handle, out nuint len);
            if (ptr is null)
            {
                return null;
            }

            if (len == 0)
            {
                return string.Empty;
            }

            if (len > int.MaxValue)
            {
                throw new ConversionException(
                    ErrorCode.InternalError,
                    $"The native string length ({len} bytes) exceeds the maximum supported size.");
            }

            return Encoding.UTF8.GetString(ptr, (int)len);
        }
        finally
        {
            if (addedRef)
            {
                handle.DangerousRelease();
            }
        }
    }
}
