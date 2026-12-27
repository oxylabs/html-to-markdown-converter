using System.Text.Json;
using Oxylabs.HtmlToMarkdownConverter;

if (!string.IsNullOrEmpty(Environment.GetEnvironmentVariable("HTM_LIBRARY_PATH")))
{
    throw new InvalidOperationException("PackageConsumerTest must run without HTM_LIBRARY_PATH so NuGet native resolution is tested.");
}

const string html =
    "<html lang='en'><head><title>Consumer Smoke</title>" +
    "<script type='application/ld+json'>{\"@type\":\"Article\",\"name\":\"Smoke\"}</script>" +
    "</head><body><nav><a href='/'>Nav</a></nav>" +
    "<main><h1>Consumer Smoke</h1><p>This paragraph verifies the packed NuGet library resolves its native binary automatically.</p></main>" +
    "</body></html>";

ConversionResult llm = HtmlConverter.Convert(html, new ConvertOptions { Url = "https://example.com/smoke" });
if (llm.Mode != Mode.Llm || !llm.Markdown.Contains("# Consumer Smoke", StringComparison.Ordinal) || llm.Markdown.Contains("Nav", StringComparison.Ordinal))
{
    throw new InvalidOperationException($"Unexpected LLM conversion output:\n{llm.Markdown}");
}

if (llm.Metadata.JsonLd.Count != 1 || llm.Metadata.JsonLd[0].GetProperty("@type").GetString() != "Article")
{
    throw new InvalidOperationException("JSON-LD deserialization failed.");
}

using (JsonDocument doc = JsonDocument.Parse(llm.ToJson()))
{
    if (doc.RootElement.GetProperty("schema_version").GetInt32() != 1)
    {
        throw new InvalidOperationException("Unexpected schema_version.");
    }
}

ConversionResult full = HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full });
if (full.Mode != Mode.Full || !full.Markdown.Contains("Nav", StringComparison.Ordinal))
{
    throw new InvalidOperationException($"Unexpected Full conversion output:\n{full.Markdown}");
}

byte[] win1251 = [.."<p>"u8, 0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2, .."</p>"u8];
ConversionResult bytesResult = HtmlConverter.ConvertBytes(
    win1251,
    new ConvertOptions { Charset = "windows-1251", Mode = Mode.Full });
if (bytesResult.Markdown != "Привет\n")
{
    throw new InvalidOperationException($"Unexpected ConvertBytes output: {bytesResult.Markdown}");
}

bool caughtTooLarge = false;
try
{
    HtmlConverter.Convert(html, new ConvertOptions { MaxInputBytes = 10 });
}
catch (ConversionException ex) when (ex.ErrorCode == ErrorCode.InputTooLarge && ex.Code == "input_too_large")
{
    caughtTooLarge = true;
}

if (!caughtTooLarge)
{
    throw new InvalidOperationException("Expected InputTooLarge ConversionException.");
}

bool caughtInvalidUrl = false;
try
{
    HtmlConverter.ConvertUrl("ftp://example.com/", apiKey: "dummy-key");
}
catch (ConversionException ex) when (ex.ErrorCode == ErrorCode.InvalidUrl && ex.Code == "invalid_url")
{
    caughtInvalidUrl = true;
}

if (!caughtInvalidUrl)
{
    throw new InvalidOperationException("Expected InvalidUrl ConversionException.");
}

Parallel.For(0, 16, i =>
{
    ConversionResult r = HtmlConverter.Convert($"<h1>Worker {i}</h1>", new ConvertOptions { Mode = Mode.Full });
    if (r.Markdown != $"# Worker {i}\n")
    {
        throw new InvalidOperationException($"Worker {i} mismatch: {r.Markdown}");
    }
});

Console.WriteLine("PackageConsumerTest passed (NuGet native resolution, JSON-LD, bytes, errors, 16-way parallel).");
