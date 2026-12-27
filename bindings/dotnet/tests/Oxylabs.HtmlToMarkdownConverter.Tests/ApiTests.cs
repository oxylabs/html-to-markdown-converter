using System.Text;
using System.Text.Json;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

public sealed class ApiTests
{
    private const string Page =
        "<title>Wing</title><meta name=description content='The new wing.'>" +
        "<nav><a href='/'>Home</a></nav>" +
        "<main><h1>New wing</h1><p>The museum opens its new wing on Saturday, with three galleries" +
        " of early <a href='/photos?utm_source=x'>photographs</a>.</p>" +
        "<img src='a.png' alt='The hall'></main>" +
        "<footer>All rights reserved.</footer>";

    [Fact]
    public void LlmIsTheDefaultAndKeepsMainContent()
    {
        ConversionResult result = HtmlConverter.Convert(Page, new ConvertOptions { Url = "https://example.com/wing" });

        Assert.Equal(1, result.SchemaVersion);
        Assert.Equal(Mode.Llm, result.Mode);
        Assert.Equal(result.Markdown, result.ToString());
        Assert.StartsWith("---\ntitle: \"Wing\"\n", result.Markdown, StringComparison.Ordinal);
        Assert.Contains("# New wing", result.Markdown, StringComparison.Ordinal);
        Assert.DoesNotContain("Home", result.Markdown, StringComparison.Ordinal);
        Assert.DoesNotContain("All rights reserved", result.Markdown, StringComparison.Ordinal);
        Assert.Contains("(https://example.com/photos)", result.Markdown, StringComparison.Ordinal);
        Assert.NotNull(result.TokenCount);
        Assert.True(result.TokenCount > 0);
        Assert.Equal("estimate-v1", result.Tokenizer);
        Assert.False(result.Truncated);
    }

    [Fact]
    public void FullModeKeepsTheWholePage()
    {
        ConversionResult result = HtmlConverter.Convert(
            Page,
            new ConvertOptions { Mode = Mode.Full, Url = "https://example.com/wing" });

        Assert.Equal(Mode.Full, result.Mode);
        Assert.Contains("Home", result.Markdown, StringComparison.Ordinal);
        Assert.Contains("All rights reserved", result.Markdown, StringComparison.Ordinal);
        Assert.DoesNotContain("---\n", result.Markdown, StringComparison.Ordinal);
    }

    [Fact]
    public void MetadataSignalsAndSourceAreDecoded()
    {
        const string html =
            "<html lang='en'><head>" +
            "<title>Wing</title>" +
            "<meta name='description' content='The new wing.'>" +
            "<link rel='canonical' href='/canonical/wing'>" +
            "<meta property='og:title' content='OG Wing'>" +
            "<meta property='og:tag' content='art'>" +
            "<meta property='og:tag' content='photos'>" +
            "<script type='application/ld+json'>{\"@context\":\"https://schema.org\",\"@type\":\"Article\",\"name\":\"Wing\"}</script>" +
            "</head><body><main><h1>New wing</h1><p>The museum opens its new wing on Saturday, " +
            "with three galleries of early photographs and guided tours from the main hall.</p></main></body></html>";

        ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions { Url = "https://example.com/wing" });

        Assert.Equal("Wing", result.Metadata.Title);
        Assert.Equal("The new wing.", result.Metadata.Description);
        Assert.Equal("en", result.Metadata.Language);
        Assert.Equal("https://example.com/canonical/wing", result.Metadata.CanonicalUrl);
        Assert.Equal("https://example.com/wing", result.Metadata.Url);
        Assert.Equal(["OG Wing"], result.Metadata.OpenGraph["og:title"]);
        Assert.Equal(["art", "photos"], result.Metadata.OpenGraph["og:tag"]);

        // Verify JSON-LD stays valid and preserves raw JSON text even after aggressive GC.
        GC.Collect();
        GC.WaitForPendingFinalizers();
        Assert.Single(result.Metadata.JsonLd);
        JsonElement block = result.Metadata.JsonLd[0];
        Assert.Equal(JsonValueKind.Object, block.ValueKind);
        Assert.Equal("Article", block.GetProperty("@type").GetString());
        Assert.Equal("Wing", block.GetProperty("name").GetString());
        Assert.Contains("\"@type\":\"Article\"", block.GetRawText(), StringComparison.Ordinal);

        Assert.Contains(result.Signals.Verdict, new[] { Verdict.Ok, Verdict.Thin });
        Assert.True(result.Signals.VisibleTextChars > 0);
        Assert.Equal(SourceKind.Input, result.Source.Kind);
        Assert.Null(result.Source.FinalUrl);
        Assert.Null(result.Source.RequestId);
        Assert.Equal(0, result.Source.Requests);
    }

    [Fact]
    public void ToJsonReturnsCanonicalJsonForm()
    {
        ConversionResult result = HtmlConverter.Convert(Page);
        using JsonDocument doc = JsonDocument.Parse(result.ToJson());

        Assert.Equal(1, doc.RootElement.GetProperty("schema_version").GetInt32());
        Assert.Equal("llm", doc.RootElement.GetProperty("mode").GetString());
        Assert.Equal(result.Markdown, doc.RootElement.GetProperty("markdown").GetString());
    }

    [Fact]
    public void OutputOptionsAffectMarkdown()
    {
        string textLinks = HtmlConverter.Convert(Page, new ConvertOptions { Links = LinkMode.Text }).Markdown;
        Assert.Contains("photographs", textLinks, StringComparison.Ordinal);
        Assert.DoesNotContain("](", textLinks, StringComparison.Ordinal);

        string keepLinks = HtmlConverter.Convert(
            Page,
            new ConvertOptions { Links = LinkMode.Keep, Url = "https://e.com/" }).Markdown;
        Assert.Contains("utm_source", keepLinks, StringComparison.Ordinal);

        string cleanLinks = HtmlConverter.Convert(
            Page,
            new ConvertOptions { Mode = Mode.Full, Links = LinkMode.Clean, Url = "https://e.com/" }).Markdown;
        Assert.DoesNotContain("utm_source", cleanLinks, StringComparison.Ordinal);
        Assert.Contains("(https://e.com/photos)", cleanLinks, StringComparison.Ordinal);

        string dropImages = HtmlConverter.Convert(Page, new ConvertOptions { Images = ImageMode.Drop }).Markdown;
        Assert.DoesNotContain("The hall", dropImages, StringComparison.Ordinal);

        string keepImages = HtmlConverter.Convert(
            Page,
            new ConvertOptions { Images = ImageMode.Keep, Url = "https://e.com/" }).Markdown;
        Assert.Contains("![The hall](https://e.com/a.png)", keepImages, StringComparison.Ordinal);

        const string withTwoImages =
            "<main><p><img src='https://e.com/a.png' alt='Hall'></p><p><img src='https://e.com/b.png'></p></main>";
        string withAltImages = HtmlConverter.Convert(
            withTwoImages,
            new ConvertOptions { Mode = Mode.Full, Images = ImageMode.WithAlt }).Markdown;
        Assert.Contains("![Hall](https://e.com/a.png)", withAltImages, StringComparison.Ordinal);
        Assert.DoesNotContain("b.png", withAltImages, StringComparison.Ordinal);

        string altOnlyImages = HtmlConverter.Convert(
            withTwoImages,
            new ConvertOptions { Mode = Mode.Full, Images = ImageMode.Alt }).Markdown;
        Assert.Contains("Hall", altOnlyImages, StringComparison.Ordinal);
        Assert.DoesNotContain("![", altOnlyImages, StringComparison.Ordinal);

        string noHeader = HtmlConverter.Convert(Page, new ConvertOptions { MetadataHeader = false }).Markdown;
        Assert.False(noHeader.StartsWith("---", StringComparison.Ordinal));

        string fullWithHeader = HtmlConverter.Convert(
            Page,
            new ConvertOptions { Mode = Mode.Full, MetadataHeader = true }).Markdown;
        Assert.StartsWith("---", fullWithHeader, StringComparison.Ordinal);
    }

    [Fact]
    public void MaxTokensTruncatesLlmAndIsIgnoredInFull()
    {
        var sb = new StringBuilder("<main>");
        for (int i = 0; i < 50; i++)
        {
            sb.Append("<p>One more paragraph of the long page.</p>");
        }

        sb.Append("</main>");
        string longPage = sb.ToString();

        ConversionResult llm = HtmlConverter.Convert(longPage, new ConvertOptions { MaxTokens = 30 });
        Assert.True(llm.Truncated);
        Assert.Contains(llm.Warnings, w => w.Code == "truncated");

        ConversionResult full = HtmlConverter.Convert(
            longPage,
            new ConvertOptions { Mode = Mode.Full, MaxTokens = 30 });
        Assert.False(full.Truncated);
        Assert.Contains(full.Warnings, w => w.Code == "max_tokens_ignored");
    }

    [Fact]
    public void MaxDepthFlattensDeeperStructure()
    {
        string nested = string.Concat(Enumerable.Repeat("<div>", 20)) + "inside" + string.Concat(Enumerable.Repeat("</div>", 20));
        ConversionResult result = HtmlConverter.Convert(nested, new ConvertOptions { Mode = Mode.Full, MaxDepth = 5 });

        Assert.Contains("inside", result.Markdown, StringComparison.Ordinal);
        Assert.Contains(result.Warnings, w => w.Code == "depth_limit_flattened");
    }

    [Fact]
    public void ConvertBytesDetectsAndOverridesCharset()
    {
        byte[] utf8 = Encoding.UTF8.GetBytes("<p>Café naïve — Grüße.</p>");
        Assert.Contains("Café", HtmlConverter.ConvertBytes(utf8).Markdown, StringComparison.Ordinal);

        // Slice span with non-zero offset to verify span pinning.
        byte[] padded = [0x20, 0x20, .. utf8, 0x20];
        ReadOnlySpan<byte> slice = padded.AsSpan(2, utf8.Length);
        Assert.Contains("Grüße", HtmlConverter.ConvertBytes(slice).Markdown, StringComparison.Ordinal);

        // Declared windows-1252 charset detected from <meta charset>.
        byte[] win1252 = [.. "<html><head><meta charset=windows-1252></head><body><p>caf"u8, 0xE9, .. "</p></body></html>"u8];
        Assert.Equal("café\n", HtmlConverter.ConvertBytes(win1252).Markdown);

        // Explicit windows-1251 charset option ("Привет").
        byte[] win1251 = [.. "<p>"u8, 0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2, .. "</p>"u8];
        ConversionResult cyrillic = HtmlConverter.ConvertBytes(
            win1251,
            new ConvertOptions { Charset = "windows-1251", Mode = Mode.Full });
        Assert.Equal("Привет\n", cyrillic.Markdown);
    }

    [Fact]
    public void HttpStatusGuidesVerdict()
    {
        ConversionResult forbidden = HtmlConverter.Convert(
            "<p>Sign in to read this page.</p>",
            new ConvertOptions { HttpStatus = 403 });
        Assert.Equal(Verdict.AccessDenied, forbidden.Signals.Verdict);
        Assert.True(forbidden.Signals.Refetch);
        Assert.Contains(forbidden.Signals.Reasons, r => r.Code == "http_status");

        ConversionResult rateLimited = HtmlConverter.Convert(
            "<p>Too many requests.</p>",
            new ConvertOptions { HttpStatus = 429 });
        Assert.Equal(Verdict.RateLimited, rateLimited.Signals.Verdict);
        Assert.True(rateLimited.Signals.Refetch);

        ConversionResult notFound = HtmlConverter.Convert(
            "<p>Page not found.</p>",
            new ConvertOptions { HttpStatus = 404 });
        Assert.Equal(Verdict.ErrorPage, notFound.Signals.Verdict);
        Assert.False(notFound.Signals.Refetch);
    }

    [Fact]
    public void APageSavedStillCompressedIsRefused()
    {
        foreach (string page in new[] { string.Concat(Enumerable.Repeat("<p>Paragraph of the page.</p>", 200)), "<p>x</p>" })
        {
            using var compressed = new MemoryStream();
            using (var gzip = new System.IO.Compression.GZipStream(compressed, System.IO.Compression.CompressionLevel.Optimal))
            {
                gzip.Write(Encoding.UTF8.GetBytes(page));
            }

            var ex = Assert.Throws<ConversionException>(() => HtmlConverter.ConvertBytes(compressed.ToArray()));
            Assert.Equal(ErrorCode.BinaryInput, ex.ErrorCode);
            Assert.Equal("binary_input", ex.Code);
            Assert.Contains("pass the page's raw HTML", ex.Message);
        }
    }

    [Fact]
    public void OptionsRecordsSupportValueEqualityAndWithExpressions()
    {
        var baseOpts = new ConvertOptions { Mode = Mode.Llm, Url = "https://example.com/" };
        var sameOpts = new ConvertOptions { Mode = Mode.Llm, Url = "https://example.com/" };
        ConvertOptions fullOpts = baseOpts with { Mode = Mode.Full };

        Assert.Equal(baseOpts, sameOpts);
        Assert.NotEqual(baseOpts, fullOpts);
        Assert.Equal(Mode.Full, fullOpts.Mode);
        Assert.Equal("https://example.com/", fullOpts.Url);

        var fetch1 = new FetchOptions { Refetch = true, MaxRequests = 2 };
        var fetch2 = new FetchOptions { Refetch = true, MaxRequests = 2 };
        Assert.Equal(fetch1, fetch2);
    }

    [Fact]
    public void NullHtmlOrUrlThrowsArgumentNullException()
    {
        Assert.Throws<ArgumentNullException>(() => HtmlConverter.Convert(null!));
        Assert.Throws<ArgumentNullException>(() => HtmlConverter.ConvertUrl(null!));
    }
}
