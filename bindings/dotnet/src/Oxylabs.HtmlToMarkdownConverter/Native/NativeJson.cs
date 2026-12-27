using System.Buffers;
using System.Globalization;
using System.Text;
using System.Text.Json;

namespace Oxylabs.HtmlToMarkdownConverter.Native;

internal static class NativeJson
{
    private static readonly UTF8Encoding StrictUtf8 = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);

    /// <summary>
    /// Throws <paramref name="code"/> when <paramref name="text"/> holds a lone surrogate, which
    /// UTF-8 cannot carry (it would become U+FFFD, a different URL or key). The value is not
    /// shown: a URL may hold a password.
    /// </summary>
    internal static void CheckText(string text, string name, ErrorCode code = ErrorCode.InvalidOption)
    {
        try
        {
            StrictUtf8.GetByteCount(text);
        }
        catch (EncoderFallbackException e)
        {
            throw new ConversionException(code, $"invalid {name}: expected text without lone surrogates", innerException: e);
        }
        catch (ArgumentException e)
        {
            throw new ConversionException(code, $"invalid {name}: more than 2 GiB as UTF-8", innerException: e);
        }
    }

    internal static ReadOnlySpan<byte> DefaultFallbackJson =>
        "{\"names\":{\"switch\":\"Refetch = true\",\"url\":\"Url\"}}"u8;

    internal static byte[]? SerializeOptions(ConvertOptions? options)
    {
        if (options is null)
        {
            return null;
        }

        var buffer = new ArrayBufferWriter<byte>(128);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            if (options.Mode is { } mode)
            {
                writer.WriteString("mode"u8, FormatMode(mode));
            }

            if (options.Url is not null)
            {
                CheckText(options.Url, "Url");
                writer.WriteString("url"u8, options.Url);
            }

            if (options.Charset is not null)
            {
                CheckText(options.Charset, "Charset");
                writer.WriteString("charset"u8, options.Charset);
            }

            if (options.HttpStatus is { } httpStatus)
            {
                writer.WriteNumber("http_status"u8, httpStatus);
            }

            if (options.Links is { } links)
            {
                writer.WriteString("links"u8, FormatLinkMode(links));
            }

            if (options.Images is { } images)
            {
                writer.WriteString("images"u8, FormatImageMode(images));
            }

            if (options.MetadataHeader is { } metadataHeader)
            {
                writer.WriteBoolean("metadata_header"u8, metadataHeader);
            }

            if (options.MaxTokens is { } maxTokens)
            {
                writer.WriteNumber("max_tokens"u8, maxTokens);
            }

            if (options.MaxInputBytes is { } maxInputBytes)
            {
                writer.WriteNumber("max_input_bytes"u8, maxInputBytes);
            }

            if (options.MaxDepth is { } maxDepth)
            {
                writer.WriteNumber("max_depth"u8, maxDepth);
            }

            writer.WriteEndObject();
        }

        return buffer.WrittenSpan.ToArray();
    }

    internal static byte[]? SerializeFallback(FetchOptions? fetch)
    {
        if (fetch is null)
        {
            return null;
        }

        var buffer = new ArrayBufferWriter<byte>(128);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            if (fetch.Refetch is { } refetch)
            {
                writer.WriteBoolean("refetch"u8, refetch);
            }

            if (fetch.JsRender is { } jsRender)
            {
                writer.WriteBoolean("js_render"u8, jsRender);
            }

            if (fetch.Location is not null)
            {
                CheckText(fetch.Location, "Location");
                writer.WriteString("location"u8, fetch.Location);
            }

            if (fetch.MaxRequests is { } maxRequests)
            {
                writer.WriteNumber("max_requests"u8, maxRequests);
            }

            writer.WritePropertyName("names"u8);
            writer.WriteStartObject();
            writer.WriteString("switch"u8, "Refetch = true"u8);
            writer.WriteString("url"u8, "Url"u8);
            writer.WriteEndObject();

            writer.WriteEndObject();
        }

        return buffer.WrittenSpan.ToArray();
    }

    private static string FormatMode(Mode mode) => mode switch
    {
        Mode.Llm => "llm",
        Mode.Full => "full",
        _ => ((int)mode).ToString(CultureInfo.InvariantCulture),
    };

    private static string FormatLinkMode(LinkMode links) => links switch
    {
        LinkMode.Keep => "keep",
        LinkMode.Clean => "clean",
        LinkMode.Text => "text",
        _ => ((int)links).ToString(CultureInfo.InvariantCulture),
    };

    private static string FormatImageMode(ImageMode images) => images switch
    {
        ImageMode.Keep => "keep",
        ImageMode.WithAlt => "with_alt",
        ImageMode.Alt => "alt",
        ImageMode.Drop => "drop",
        _ => ((int)images).ToString(CultureInfo.InvariantCulture),
    };
}
