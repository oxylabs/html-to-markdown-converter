using Oxylabs.HtmlToMarkdownConverter.Native;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

public sealed class ErrorTests
{
    private const string Page = "<main><h1>New wing</h1><p>Opens on Saturday.</p></main>";

    public static TheoryData<ConvertOptions, string> InvalidConvertOptions => new()
    {
        { new ConvertOptions { Mode = (Mode)99 }, "mode" },
        { new ConvertOptions { Links = (LinkMode)99 }, "links" },
        { new ConvertOptions { Images = (ImageMode)99 }, "images" },
        { new ConvertOptions { MaxTokens = 0 }, "max_tokens" },
        { new ConvertOptions { MaxTokens = -1 }, "max_tokens" },
        { new ConvertOptions { MaxTokens = long.MinValue }, "max_tokens" },
        { new ConvertOptions { HttpStatus = 99 }, "http_status" },
        { new ConvertOptions { HttpStatus = 600 }, "http_status" },
        { new ConvertOptions { HttpStatus = -1 }, "http_status" },
        { new ConvertOptions { HttpStatus = 70_000 }, "http_status" },
        { new ConvertOptions { Url = "not a url" }, "url" },
        { new ConvertOptions { Url = "/news" }, "url" },
        { new ConvertOptions { Url = "ftp://example.com/" }, "url" },
        { new ConvertOptions { Url = "javascript:alert(1)" }, "url" },
        { new ConvertOptions { Url = "https://example.com/\0" }, "url" },
        { new ConvertOptions { Url = "https://example.com/\uD800" }, "Url" },
        { new ConvertOptions { Charset = "no-such-encoding" }, "charset" },
        { new ConvertOptions { MaxDepth = 0 }, "max_depth" },
        { new ConvertOptions { MaxDepth = 1025 }, "max_depth" },
        { new ConvertOptions { MaxDepth = -5 }, "max_depth" },
        { new ConvertOptions { MaxDepth = int.MaxValue }, "max_depth" },
        { new ConvertOptions { MaxDepth = int.MinValue }, "max_depth" },
        { new ConvertOptions { MaxInputBytes = 0 }, "max_input_bytes" },
        { new ConvertOptions { MaxInputBytes = -1 }, "max_input_bytes" },
        { new ConvertOptions { MaxInputBytes = 1_073_741_825 }, "max_input_bytes" },
        { new ConvertOptions { MaxInputBytes = long.MaxValue }, "max_input_bytes" },
    };

    /// <summary>An undefined enum value reaches the converter as the same text in every culture.</summary>
    [Fact]
    public void UndefinedEnumValuesAreSentTheSameInEveryCulture()
    {
        System.Globalization.CultureInfo culture = System.Globalization.CultureInfo.CurrentCulture;
        try
        {
            // Swedish writes a minus sign (U+2212), not a hyphen-minus.
            System.Globalization.CultureInfo.CurrentCulture = new System.Globalization.CultureInfo("sv-SE");
            Assert.Equal("\u2212", (-5).ToString(System.Globalization.CultureInfo.CurrentCulture)[..1]);
            foreach (ConvertOptions options in new[]
            {
                new ConvertOptions { Mode = (Mode)(-5) },
                new ConvertOptions { Links = (LinkMode)(-5) },
                new ConvertOptions { Images = (ImageMode)(-5) },
            })
            {
                ConversionException ex = Assert.Throws<ConversionException>(() => HtmlConverter.Convert(Page, options));
                Assert.Equal(ErrorCode.InvalidOption, ex.ErrorCode);
                Assert.Contains("-5", ex.Message, StringComparison.Ordinal);
            }
        }
        finally
        {
            System.Globalization.CultureInfo.CurrentCulture = culture;
        }
    }

    [Theory]
    [MemberData(nameof(InvalidConvertOptions))]
    public void InvalidConvertOptionsThrowInvalidOption(ConvertOptions options, string name)
    {
        ConversionException ex = Assert.Throws<ConversionException>(() => HtmlConverter.Convert(Page, options));

        Assert.Equal(ErrorCode.InvalidOption, ex.ErrorCode);
        Assert.Equal("invalid_option", ex.Code);
        Assert.Null(ex.HttpStatus);
        Assert.StartsWith($"invalid {name}", ex.Message, StringComparison.Ordinal);
    }

    [Fact]
    public void AStringOver2GiBAsUtf8IsRefusedAsAConversionError()
    {
        // 720 million three-byte characters: about 2.16 GB as UTF-8, more than an array holds.
        string huge = new('\u0800', 720_000_000);

        ConversionException text = Assert.Throws<ConversionException>(() => HtmlConverter.Convert(huge));
        Assert.Equal(ErrorCode.InputTooLarge, text.ErrorCode);

        ConversionException url = Assert.Throws<ConversionException>(() => HtmlConverter.ConvertUrl(huge));
        Assert.Equal(ErrorCode.InvalidUrl, url.ErrorCode);
    }

    public static TheoryData<FetchOptions> InvalidFetchOptions => new()
    {
        new FetchOptions { Location = "Germany" },
        new FetchOptions { Location = "D" },
        new FetchOptions { Location = "D1" },
        new FetchOptions { Location = "" },
        new FetchOptions { MaxRequests = 0 },
        new FetchOptions { MaxRequests = 4 },
        new FetchOptions { MaxRequests = -1 },
        new FetchOptions { MaxRequests = int.MaxValue },
        new FetchOptions { MaxRequests = int.MinValue },
    };

    [Theory]
    [MemberData(nameof(InvalidFetchOptions))]
    public void InvalidFetchOptionsThrowEvenWithoutRefetch(FetchOptions fetch)
    {
        ConversionException ex = Assert.Throws<ConversionException>(() => HtmlConverter.Convert(Page, fetch: fetch));

        Assert.Equal(ErrorCode.InvalidOption, ex.ErrorCode);
        Assert.Equal("invalid_option", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    [Fact]
    public void UnknownAndMalformedJsonOptionsThrowInvalidOption()
    {
        ConversionException unknownOption = Assert.Throws<ConversionException>(
            () => HtmlConverter.InvokeRaw(
                HtmlConverter.EntryKind.Text,
                "<p>hi</p>"u8,
                "{\"colour\":\"red\"}"u8,
                NativeJson.DefaultFallbackJson,
                null));
        Assert.Equal(ErrorCode.InvalidOption, unknownOption.ErrorCode);
        Assert.Equal("invalid_option", unknownOption.Code);
        Assert.Contains("colour", unknownOption.Message, StringComparison.Ordinal);

        ConversionException unknownFallback = Assert.Throws<ConversionException>(
            () => HtmlConverter.InvokeRaw(
                HtmlConverter.EntryKind.Text,
                "<p>hi</p>"u8,
                ReadOnlySpan<byte>.Empty,
                "{\"unknown_key\":true}"u8,
                null));
        Assert.Equal(ErrorCode.InvalidOption, unknownFallback.ErrorCode);
        Assert.Contains("unknown_key", unknownFallback.Message, StringComparison.Ordinal);

        ConversionException malformed = Assert.Throws<ConversionException>(
            () => HtmlConverter.InvokeRaw(
                HtmlConverter.EntryKind.Text,
                "<p>hi</p>"u8,
                "{"u8,
                NativeJson.DefaultFallbackJson,
                null));
        Assert.Equal(ErrorCode.InvalidOption, malformed.ErrorCode);
    }

    [Fact]
    public void InputOverMaxInputBytesThrowsInputTooLarge()
    {
        var opts = new ConvertOptions { MaxInputBytes = 10 };

        ConversionException textEx = Assert.Throws<ConversionException>(() => HtmlConverter.Convert(Page, opts));
        Assert.Equal(ErrorCode.InputTooLarge, textEx.ErrorCode);
        Assert.Equal("input_too_large", textEx.Code);
        Assert.Null(textEx.HttpStatus);

        ConversionException bytesEx = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertBytes("<p>more than ten bytes</p>"u8, opts));
        Assert.Equal(ErrorCode.InputTooLarge, bytesEx.ErrorCode);
        Assert.Equal("input_too_large", bytesEx.Code);
        Assert.Null(bytesEx.HttpStatus);
    }

    [Theory]
    [InlineData("ftp://example.com/")]
    [InlineData("http://127.0.0.1/")]
    [InlineData("http://localhost:3000/")]
    [InlineData("not a url")]
    public void InvalidUrlThrowsInvalidUrl(string url)
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl(url, apiKey: "dummy-key"));

        Assert.Equal(ErrorCode.InvalidUrl, ex.ErrorCode);
        Assert.Equal("invalid_url", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    [Fact]
    public void UrlWithALoneSurrogateThrowsInvalidUrlBeforeAnyRequest()
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl("https://example.com/\uD800", apiKey: "dummy-key"));

        Assert.Equal(ErrorCode.InvalidUrl, ex.ErrorCode);
        Assert.Equal("invalid_url", ex.Code);
    }

    [Fact]
    public void ApiKeyWithALoneSurrogateThrowsInvalidOption()
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl("https://example.com/", apiKey: "dummy-key\uDC00"));

        Assert.Equal(ErrorCode.InvalidOption, ex.ErrorCode);
        Assert.DoesNotContain("dummy-key", ex.Message);
    }

    [Theory]
    [InlineData("url")]
    [InlineData("charset")]
    [InlineData("location")]
    public void OptionTextWithALoneSurrogateThrowsInvalidOption(string option)
    {
        ConversionException ex = Assert.Throws<ConversionException>(() => option switch
        {
            "url" => HtmlConverter.Convert(Page, new ConvertOptions { Url = "https://example.com/\uD800" }),
            "charset" => HtmlConverter.Convert(Page, new ConvertOptions { Charset = "utf\uD8008" }),
            _ => HtmlConverter.Convert(Page, fetch: new FetchOptions { Location = "D\uD800" }),
        });

        Assert.Equal(ErrorCode.InvalidOption, ex.ErrorCode);
    }

    [Fact]
    public unsafe void NullPointerWithNonZeroLengthThrowsInvalidArgument()
    {
        NativeMethods.EnsureInitialized();
        using SafeHtmResultHandle handle = NativeMethods.Convert(null, 3, null, 0, null, 0, null, 0);

        ConversionException ex = Assert.Throws<ConversionException>(() => HtmlConverter.DecodeHandle(handle));

        Assert.Equal(ErrorCode.InvalidArgument, ex.ErrorCode);
        Assert.Equal("invalid_argument", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    [Fact]
    public void InvalidHandleThrowsInternalError()
    {
        using var nullHandle = new SafeHtmResultHandle(IntPtr.Zero, ownsHandle: false);
        ConversionException ex = Assert.Throws<ConversionException>(() => HtmlConverter.DecodeHandle(nullHandle));

        Assert.Equal(ErrorCode.InternalError, ex.ErrorCode);
        Assert.Equal("internal_error", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    [Fact]
    public void AllErrorCodesMapToExpectedStableStringsAndStatuses()
    {
        (int Status, ErrorCode EnumValue, string StableCode)[] expected =
        [
            (1, ErrorCode.InvalidOption, "invalid_option"),
            (2, ErrorCode.InputTooLarge, "input_too_large"),
            (3, ErrorCode.InvalidUrl, "invalid_url"),
            (4, ErrorCode.OxylabsApiError, "oxylabs_api_error"),
            (5, ErrorCode.OxylabsTimeout, "oxylabs_timeout"),
            (6, ErrorCode.NetworkError, "network_error"),
            (7, ErrorCode.FallbackNotConfigured, "fallback_not_configured"),
            (8, ErrorCode.RequestLimitReached, "request_limit_reached"),
            (9, ErrorCode.InternalError, "internal_error"),
            (10, ErrorCode.InvalidArgument, "invalid_argument"),
            (11, ErrorCode.BinaryInput, "binary_input"),
        ];

        Assert.Equal(Enum.GetValues<ErrorCode>().Length, expected.Length);

        foreach ((int status, ErrorCode enumValue, string stableCode) in expected)
        {
            Assert.Equal(enumValue, ConversionException.FromNativeStatus(status));
            Assert.Equal(stableCode, ConversionException.ToStableCode(enumValue));
            var ex = new ConversionException(enumValue, "msg");
            Assert.Equal(enumValue, ex.ErrorCode);
            Assert.Equal(stableCode, ex.Code);
        }

        // Unknown future native statuses map to InternalError per the ABI contract.
        Assert.Equal(ErrorCode.InternalError, ConversionException.FromNativeStatus(999));
        Assert.Equal(ErrorCode.InternalError, ConversionException.FromNativeStatus(-1));
    }
}
