using System.Buffers;
using System.Text;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

public sealed class EdgeCaseTests
{
    [Theory]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData("\n\t\r\n")]
    public void EmptyTextInputProducesEmptyVerdict(string html)
    {
        ConversionResult result = HtmlConverter.Convert(html);
        Assert.Equal(string.Empty, result.Markdown);
        Assert.Equal(Verdict.Empty, result.Signals.Verdict);
        Assert.True(result.Signals.Refetch);
    }

    [Fact]
    public void EmptyByteInputsProduceEmptyVerdict()
    {
        ConversionResult empty = HtmlConverter.ConvertBytes(ReadOnlySpan<byte>.Empty);
        Assert.Equal(string.Empty, empty.Markdown);
        Assert.Equal(Verdict.Empty, empty.Signals.Verdict);

        ConversionResult newline = HtmlConverter.ConvertBytes("\n"u8);
        Assert.Equal(string.Empty, newline.Markdown);
        Assert.Equal(Verdict.Empty, newline.Signals.Verdict);
    }

    [Fact]
    public void LoneUtf16SurrogatesBecomeReplacementCharacters()
    {
        string highSurrogate = "<p>a\uD800b</p>";
        string lowSurrogate = "<p>a\uDC00b</p>";

        ConversionResult high = HtmlConverter.Convert(highSurrogate, new ConvertOptions { Mode = Mode.Full });
        ConversionResult low = HtmlConverter.Convert(lowSurrogate, new ConvertOptions { Mode = Mode.Full });

        Assert.Equal("a\uFFFDb\n", high.Markdown);
        Assert.Equal("a\uFFFDb\n", low.Markdown);
    }

    [Fact]
    public void SinglePassUtf8EncodingMatchesEncodingUtf8AcrossBoundariesAndSurrogates()
    {
        // Exercise small inputs, ArrayPool power-of-two bucket overflow (1024), multi-byte UTF-8,
        // valid surrogate pairs, and every lone-surrogate pattern at the grow boundary.
        string[] cases =
        [
            new string('a', 341),
            new string('a', 342),
            new string('\u4E2D', 341),
            new string('\u4E2D', 342),
            new string('a', 1020) + "\uD83D\uDE00" + "b",
            new string('a', 1021) + "\uD83D\uDE00" + "b",
            new string('a', 1022) + "\uD83D\uDE00",
            new string('a', 1022) + "\uD800" + "b",
            new string('a', 1021) + "\uD800\uD801" + "b",
            new string('a', 1022) + "\uDC00" + "b",
            new string('a', 1022) + "\uDC00\uD800" + "b",
            new string('a', 1021) + "\uD800\uD83D\uDE00" + "b",
            new string('a', 1020) + "\uD83D\uDE00\uD800" + "b",
            new string('\u4E2D', 2000) + "\uD800\uDC00\uD800\uD83D\uDE00",
            new string('\u00E9', 1024),
            new string('\u4E2D', 100_000),
        ];

        foreach (string text in cases)
        {
            byte[] expected = Encoding.UTF8.GetBytes(text);
            byte[] rented = HtmlConverter.EncodeUtf8ToPooledBuffer(text, clearOnReturn: true, out int written);
            try
            {
                Assert.Equal(expected.Length, written);
                Assert.True(expected.AsSpan().SequenceEqual(rented.AsSpan(0, written)));
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(rented, clearArray: true);
            }

            // Also verify end-to-end Convert matches ConvertBytes on the UTF-8 encoding.
            string html = "<p>" + text + "</p>";
            byte[] htmlUtf8 = Encoding.UTF8.GetBytes(html);
            var opts = new ConvertOptions { Mode = Mode.Full };
            Assert.Equal(
                HtmlConverter.ConvertBytes(htmlUtf8, opts).Markdown,
                HtmlConverter.Convert(html, opts).Markdown);
        }
    }

    [Fact]
    public void InvalidUtf8BytesAreReplacedWithWarning()
    {
        byte[] broken = [.. "<p>caf"u8, 0xC3, .. " au lait "u8, 0xFF, .. "</p>"u8];

        ConversionResult result = HtmlConverter.ConvertBytes(
            broken,
            new ConvertOptions { Mode = Mode.Full, Charset = "utf-8" });

        Assert.Contains("\uFFFD", result.Markdown, StringComparison.Ordinal);
        Assert.Contains(result.Warnings, w => w.Code == "invalid_bytes_replaced");
    }

    [Fact]
    public void EmbeddedNulNeverReachesOutput()
    {
        ConversionResult fromText = HtmlConverter.Convert("<p>a\0b</p>", new ConvertOptions { Mode = Mode.Full });
        Assert.DoesNotContain('\0', fromText.Markdown);

        ConversionResult fromBytes = HtmlConverter.ConvertBytes("<p>a\0b</p>"u8, new ConvertOptions { Mode = Mode.Full });
        Assert.DoesNotContain('\0', fromBytes.Markdown);
    }

    [Fact]
    public void BrokenHtmlNeverThrows()
    {
        ConversionResult result = HtmlConverter.Convert(
            "<div><p>unclosed <b>bold <i>both<table><tr><td>cell</div>",
            new ConvertOptions { Mode = Mode.Full });
        Assert.Contains("unclosed", result.Markdown, StringComparison.Ordinal);
    }

    [Fact]
    public void DeepNestingDoesNotCrash()
    {
        const int depth = 100_000;
        var sb = new StringBuilder(depth * 11 + 4);
        for (int i = 0; i < depth; i++)
        {
            sb.Append("<div>");
        }

        sb.Append("deep");
        for (int i = 0; i < depth; i++)
        {
            sb.Append("</div>");
        }

        ConversionResult result = HtmlConverter.Convert(sb.ToString(), new ConvertOptions { Mode = Mode.Full });
        Assert.Contains("deep", result.Markdown, StringComparison.Ordinal);
    }

    [Theory]
    [InlineData(64, 1)]
    [InlineData(65, 0)]
    public void JsonLdIsKeptUpToTheCoreDepthLimitAndParses(int depth, int kept)
    {
        string block = new string('[', depth) + new string(']', depth);
        ConversionResult result = HtmlConverter.Convert(
            $"<script type=\"application/ld+json\">{block}</script><p>x</p>");
        Assert.Equal(kept, result.Metadata.JsonLd.Count);
        if (kept == 1)
        {
            Assert.Equal(block, result.Metadata.JsonLd[0].GetRawText());
        }
    }

    [Fact]
    public void VeryLargeInputConverts()
    {
        const string paragraph = "<p>A paragraph of a very long page, repeated many times.</p>";
        const int repeats = 200_000;
        var sb = new StringBuilder(paragraph.Length * repeats + 16);
        sb.Append("<main>");
        for (int i = 0; i < repeats; i++)
        {
            sb.Append(paragraph);
        }

        sb.Append("</main>");
        string html = sb.ToString();
        Assert.True(html.Length > 10_000_000);

        ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full });
        Assert.Contains("A paragraph of a very long page", result.Markdown, StringComparison.Ordinal);
        Assert.True(result.Markdown.Length > 5_000_000);
    }

    [Fact]
    public void DeeplyNestedJsonLdAboveDefaultSystemTextJsonDepthDeserializes()
    {
        // Core accepts JSON-LD nested up to 64 levels; wrapped inside metadata.json_ld,
        // the total JSON depth is 67, which exceeds System.Text.Json's default MaxDepth of 64.
        const int nesting = 64;
        var json = new StringBuilder();
        for (int i = 0; i < nesting; i++)
        {
            json.Append("{\"a\":");
        }

        json.Append('1');
        for (int i = 0; i < nesting; i++)
        {
            json.Append('}');
        }

        string html = $"<html><head><script type='application/ld+json'>{json}</script></head><body><p>hi</p></body></html>";
        ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full });

        Assert.Single(result.Metadata.JsonLd);
        Assert.StartsWith("{\"a\":", result.Metadata.JsonLd[0].GetRawText(), StringComparison.Ordinal);
    }
}
