package com.oxylabs.htmltomarkdown;

import java.util.Objects;
import java.util.OptionalInt;

/**
 * Converts HTML to Markdown. Thread-safe; each call blocks the calling thread until finished
 * (non-fetching conversions run on that thread, while calls that may fetch run on a library-owned
 * thread).
 *
 * <p>Broken HTML is never an error. A call fails with {@link ConversionException} when an option
 * is invalid, the input is too large, or a fetch through the Oxylabs Web API fails. The first call
 * loads the native library and throws {@link UnsatisfiedLinkError} if it cannot.
 */
public final class HtmlToMarkdown {
    private HtmlToMarkdown() {}

    /**
     * Converts HTML text with the default options. A lone surrogate becomes U+FFFD.
     *
     * @param html the HTML
     * @return the result
     */
    public static ConversionResult convert(String html) {
        return convert(html, ConvertOptions.defaults());
    }

    /**
     * Converts HTML text. A lone surrogate becomes U+FFFD. With {@link
     * ConvertOptions.Builder#refetch(boolean) refetch(true)} and a {@link
     * ConvertOptions.Builder#url(String) url}, a page that is not its content is fetched again
     * through the Oxylabs Web API.
     *
     * @param html the HTML
     * @param options the options; null for the defaults
     * @return the result
     */
    public static ConversionResult convert(String html, ConvertOptions options) {
        Objects.requireNonNull(html, "html");
        Native.ensureLoaded();
        ConvertOptions o = options == null ? ConvertOptions.defaults() : options;
        byte[] key = o.apiKey == null ? null : Utf8.encodeExact(o.apiKey, "apiKey", ErrorCode.INVALID_OPTION);
        return finish(Native.convertString(
                html, Utf8.encode(JsonWriter.options(o)), Utf8.encode(JsonWriter.fallback(o)), key));
    }

    /**
     * Converts HTML bytes in any encoding with the default options. The encoding is detected
     * from the page.
     *
     * @param html the HTML
     * @return the result
     */
    public static ConversionResult convertBytes(byte[] html) {
        return convertBytes(html, ConvertOptions.defaults());
    }

    /**
     * Converts HTML bytes in any encoding: the {@link ConvertOptions.Builder#charset(String)
     * charset} option's, or else detected from the page.
     *
     * @param html the HTML
     * @param options the options; null for the defaults
     * @return the result
     */
    public static ConversionResult convertBytes(byte[] html, ConvertOptions options) {
        return run(Native.SOURCE_BYTES, Objects.requireNonNull(html, "html"), options);
    }

    /**
     * Fetches a page through the Oxylabs Web API and converts it, with the default options: 1 to
     * 3 paid requests. The API key is read from {@code OXYLABS_WEB_API_KEY}.
     *
     * @param url the page's absolute http or https URL
     * @return the result
     */
    public static ConversionResult convertUrl(String url) {
        return convertUrl(url, ConvertOptions.defaults());
    }

    /**
     * Fetches a page through the Oxylabs Web API and converts it: 1 to {@link
     * ConvertOptions.Builder#maxRequests(int) maxRequests} (default 3) paid requests. No request
     * is made when the URL or an option is invalid, or no API key is set. The options' {@link
     * ConvertOptions.Builder#url(String) url} and {@link ConvertOptions.Builder#httpStatus(int)
     * httpStatus} are checked, but the fetched page's URL and status are used; {@link
     * ConvertOptions.Builder#refetch(boolean) refetch} is ignored, and {@link
     * ConvertOptions.Builder#charset(String) charset} applies to the fetched page.
     *
     * @param url the page's absolute http or https URL
     * @param options the options; null for the defaults
     * @return the result
     */
    public static ConversionResult convertUrl(String url, ConvertOptions options) {
        Objects.requireNonNull(url, "url");
        Native.ensureLoaded();
        return run(Native.SOURCE_URL, Utf8.encodeExact(url, "url", ErrorCode.INVALID_URL), options);
    }

    private static ConversionResult run(int source, byte[] input, ConvertOptions options) {
        // Loaded first, so that a missing library is told before anything else.
        Native.ensureLoaded();
        ConvertOptions o = options == null ? ConvertOptions.defaults() : options;
        byte[] key = o.apiKey == null ? null : Utf8.encodeExact(o.apiKey, "apiKey", ErrorCode.INVALID_OPTION);
        return run(source, input, Utf8.encode(JsonWriter.options(o)), Utf8.encode(JsonWriter.fallback(o)), key);
    }

    static ConversionResult run(int source, byte[] input, byte[] options, byte[] fallback, byte[] key) {
        Native.ensureLoaded();
        return finish(Native.convert(source, input, options, fallback, key));
    }

    private static ConversionResult finish(long result) {
        if (result == 0) {
            throw new ConversionException(ErrorCode.INTERNAL_ERROR, ErrorCode.INTERNAL_ERROR.codeName(),
                    "the native library returned no result", OptionalInt.empty());
        }
        try {
            byte[][] texts = new byte[1][];
            long[] fields = Native.read(result, texts);
            if (fields != null) {
                return ResultReader.read(fields, texts[0]);
            }
            int status = Native.status(result);
            if (status == 0) {
                throw new ConversionException(ErrorCode.INTERNAL_ERROR, ErrorCode.INTERNAL_ERROR.codeName(),
                        "the native library succeeded but its result could not be read", OptionalInt.empty());
            }
            ErrorCode code = ErrorCode.fromStatus(status);
            int httpStatus = Native.httpStatus(result);
            throw new ConversionException(
                    code,
                    text(result, Native.TEXT_CODE, code.codeName()),
                    text(result, Native.TEXT_MESSAGE, "the conversion failed"),
                    httpStatus > 0 ? OptionalInt.of(httpStatus) : OptionalInt.empty());
        } finally {
            Native.free(result);
        }
    }

    private static String text(long result, int which, String otherwise) {
        byte[] bytes = Native.text(result, which);
        return bytes == null ? otherwise : Utf8.decode(bytes);
    }
}
