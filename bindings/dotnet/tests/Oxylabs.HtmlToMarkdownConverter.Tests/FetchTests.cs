using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

/// <summary>
/// Tests URL conversion and refetching against a local loopback stand-in server.
/// Each scenario executes in an isolated child process with a clean environment (OXYLABS_WEB_API_KEY
/// unset, OXYLABS_BASE_URL set to 127.0.0.1) and a temporary working directory containing no .env
/// file, ensuring native getenv sees the exact test settings and no external request can ever occur.
/// </summary>
public sealed class FetchTests
{
    private const string DummyKey = "dotnet-test-key-QX9z";

    private const string Article =
        "<html><head><title>New wing</title></head><body><main><h1>The museum opens its new wing</h1>" +
        "<p>The museum opens its new wing on Saturday, with three galleries of early photographs. " +
        "The building doubles the space for the permanent collection, and the first exhibition shows " +
        "paintings that have been in storage for decades. Entry is free for the first month, and " +
        "guided tours start every hour from the main hall.</p>" +
        "<p>The architects kept the old facade and added a glass roof over the courtyard, which now " +
        "holds the cafe and the shop. Opening hours stay the same: ten to six, and until nine on Thursdays.</p>" +
        "</main></body></html>";

    private const string Challenge =
        "<!DOCTYPE html><html><head><title>Just a moment...</title></head><body>" +
        "<div class=\"main-wrapper\"><div class=\"main-content\"><h1 class=\"site-name\">example.com</h1>" +
        "<p>Verifying you are human. This may take a few seconds.</p></div></div>" +
        "<script src=\"/security/challenge/run.js?id=8a1b2c3d4e5f\"></script></body></html>";

    private static readonly string[] ClearedVariables =
    [
        "OXYLABS_WEB_API_KEY",
        "OXYLABS_BASE_URL",
        "HTM_OXYLABS_TIMEOUT_SECS",
        "HTM_OXYLABS_RATE_LIMIT",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "all_proxy",
        "no_proxy",
    ];

    [Fact]
    public void ConvertUrlFetchesAndConvertsThroughStandIn()
    {
        using var server = new StandInServer();
        server.EnqueueHtml(Article);

        RunProbe("fetch-convert-url", server.BaseUrl);

        Assert.Single(server.RequestBodies);
        using JsonDocument req = JsonDocument.Parse(server.RequestBodies[0]);
        Assert.Equal("https://example.com/wing", req.RootElement.GetProperty("url").GetString());
    }

    [Fact]
    public void ConvertUrlPassesJsRenderLocationAndReadsKeyFromEnvironment()
    {
        using var server = new StandInServer();
        server.EnqueueHtml(Article);

        RunProbe(
            "fetch-env-key",
            server.BaseUrl,
            new Dictionary<string, string>(StringComparer.Ordinal) { ["OXYLABS_WEB_API_KEY"] = DummyKey });

        Assert.Single(server.RequestBodies);
        using JsonDocument req = JsonDocument.Parse(server.RequestBodies[0]);
        Assert.True(req.RootElement.GetProperty("run_js").GetBoolean());
        Assert.Equal("DE", req.RootElement.GetProperty("location").GetString());
    }

    [Fact]
    public void ConvertUrlWithoutKeyThrowsFallbackNotConfigured()
    {
        using var server = new StandInServer();

        RunProbe("fetch-no-key", server.BaseUrl);

        Assert.Empty(server.RequestBodies);
    }

    [Fact]
    public void EmptyOrInvalidExplicitApiKeyIsRejectedAndNeverEchoed()
    {
        using var server = new StandInServer();

        // Even with a valid environment key set, an explicit empty/bad key must be rejected.
        RunProbe(
            "fetch-invalid-key",
            server.BaseUrl,
            new Dictionary<string, string>(StringComparer.Ordinal) { ["OXYLABS_WEB_API_KEY"] = DummyKey });

        Assert.Empty(server.RequestBodies);
    }

    [Fact]
    public void ApiErrorKeepsHttpStatusAndRedactsKey()
    {
        using var server = new StandInServer();
        string refused = JsonSerializer.Serialize(new
        {
            status = 401,
            title = "UNAUTHORIZED",
            detail = $"Bad key {DummyKey} rejected.",
        });
        server.EnqueueStatus(401, refused);
        server.EnqueueStatus(401, refused);

        RunProbe("fetch-api-error", server.BaseUrl);

        Assert.Equal(2, server.RequestBodies.Count);
    }

    [Fact]
    public void TimeoutThrowsOxylabsTimeout()
    {
        using var server = new StandInServer();
        server.EnqueueStatus(200, "{}", delay: TimeSpan.FromSeconds(3));

        RunProbe(
            "fetch-timeout",
            server.BaseUrl,
            new Dictionary<string, string>(StringComparer.Ordinal) { ["HTM_OXYLABS_TIMEOUT_SECS"] = "1" });
    }

    [Fact]
    public void UnreachableServerThrowsNetworkError()
    {
        int closedPort;
        using (var probe = new TcpListener(IPAddress.Loopback, 0))
        {
            probe.Start();
            closedPort = ((IPEndPoint)probe.LocalEndpoint).Port;
        }

        RunProbe("fetch-network-error", $"http://127.0.0.1:{closedPort}");
    }

    [Fact]
    public void RateLimitThrowsRequestLimitReached()
    {
        using var server = new StandInServer();
        server.EnqueueHtml(Article);

        RunProbe(
            "fetch-rate-limit",
            server.BaseUrl,
            new Dictionary<string, string>(StringComparer.Ordinal) { ["HTM_OXYLABS_RATE_LIMIT"] = "1/1h" });

        Assert.Single(server.RequestBodies);
    }

    [Fact]
    public void RefetchFlowWorksForConvertAndConvertBytesAndUsesDotNetMessageNames()
    {
        using var server = new StandInServer();
        server.EnqueueHtml(Article);
        server.EnqueueHtml(Article);

        RunProbe("fetch-refetch-flow", server.BaseUrl);

        Assert.Equal(2, server.RequestBodies.Count);
    }

    [Fact]
    public void BadOptionsOrUrlNeverContactServer()
    {
        using var server = new StandInServer();

        RunProbe("fetch-bad-options", server.BaseUrl);

        Assert.Empty(server.RequestBodies);
    }

    // ---- Child-process probe bodies (dispatched by TestProgram --child-probe) ----

    internal static void ProbeConvertUrlFetches()
    {
        ConversionResult result = HtmlConverter.ConvertUrl(
            "https://example.com/wing",
            new ConvertOptions { MetadataHeader = false },
            apiKey: DummyKey);

        Assert.StartsWith("# The museum opens its new wing\n", result.Markdown, StringComparison.Ordinal);
        Assert.Equal(SourceKind.Oxylabs, result.Source.Kind);
        Assert.Equal("https://example.com/wing", result.Source.FinalUrl);
        Assert.Equal("req-dotnet", result.Source.RequestId);
        Assert.Equal(1, result.Source.Requests);
        Assert.Equal(["fetched_via_oxylabs"], result.Warnings.Select(w => w.Code));
    }

    internal static void ProbeConvertUrlEnvKeyAndOptions()
    {
        ConversionResult result = HtmlConverter.ConvertUrl(
            "https://example.com/",
            fetch: new FetchOptions { JsRender = true, Location = "de", MaxRequests = 2 });

        Assert.Equal(SourceKind.Oxylabs, result.Source.Kind);
    }

    internal static void ProbeConvertUrlWithoutKey()
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl("https://example.com/"));

        Assert.Equal(ErrorCode.FallbackNotConfigured, ex.ErrorCode);
        Assert.Equal("fallback_not_configured", ex.Code);
        Assert.Null(ex.HttpStatus);
        Assert.Contains("OXYLABS_WEB_API_KEY", ex.Message, StringComparison.Ordinal);
    }

    internal static void ProbeInvalidExplicitApiKey()
    {
        foreach (string badKey in new[] { "", "two words", "tab\tkey" })
        {
            ConversionException ex = Assert.Throws<ConversionException>(
                () => HtmlConverter.ConvertUrl("https://example.com/", apiKey: badKey));

            Assert.Equal(ErrorCode.InvalidOption, ex.ErrorCode);
            Assert.Equal("invalid_option", ex.Code);
            Assert.Contains("oxylabs_api_key", ex.Message, StringComparison.Ordinal);
            Assert.Contains("***", ex.Message, StringComparison.Ordinal);
            if (badKey.Length > 0)
            {
                Assert.DoesNotContain(badKey, ex.Message, StringComparison.Ordinal);
            }
        }
    }

    internal static void ProbeApiError()
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl(
                "https://example.com/",
                fetch: new FetchOptions { MaxRequests = 1 },
                apiKey: DummyKey));

        Assert.Equal(ErrorCode.OxylabsApiError, ex.ErrorCode);
        Assert.Equal("oxylabs_api_error", ex.Code);
        Assert.Equal(401, ex.HttpStatus);
        Assert.DoesNotContain(DummyKey, ex.Message, StringComparison.Ordinal);

        ConversionResult refetched = HtmlConverter.Convert(
            Challenge,
            new ConvertOptions { Url = "https://example.com/" },
            new FetchOptions { Refetch = true, MaxRequests = 1 },
            DummyKey);

        Assert.Contains(refetched.Warnings, w => w.Code == "fallback_failed");
        Assert.DoesNotContain(DummyKey, refetched.ToJson(), StringComparison.Ordinal);
        Assert.All(refetched.Warnings, w => Assert.DoesNotContain(DummyKey, w.Message, StringComparison.Ordinal));
    }

    internal static void ProbeTimeout()
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl(
                "https://example.com/",
                fetch: new FetchOptions { MaxRequests = 1 },
                apiKey: DummyKey));

        Assert.Equal(ErrorCode.OxylabsTimeout, ex.ErrorCode);
        Assert.Equal("oxylabs_timeout", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    internal static void ProbeNetworkError()
    {
        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl(
                "https://example.com/",
                fetch: new FetchOptions { MaxRequests = 1 },
                apiKey: DummyKey));

        Assert.Equal(ErrorCode.NetworkError, ex.ErrorCode);
        Assert.Equal("network_error", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    internal static void ProbeRateLimit()
    {
        ConversionResult first = HtmlConverter.ConvertUrl("https://example.com/first", apiKey: DummyKey);
        Assert.Equal(SourceKind.Oxylabs, first.Source.Kind);

        ConversionException ex = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl("https://example.com/second", apiKey: DummyKey));

        Assert.Equal(ErrorCode.RequestLimitReached, ex.ErrorCode);
        Assert.Equal("request_limit_reached", ex.Code);
        Assert.Null(ex.HttpStatus);
    }

    internal static void ProbeRefetchFlow()
    {
        // Without Refetch = true, even with a key, no network request is made.
        ConversionResult plain = HtmlConverter.Convert(
            Challenge,
            new ConvertOptions { Url = "https://example.com/" },
            apiKey: DummyKey);
        Assert.Equal(SourceKind.Input, plain.Source.Kind);
        Assert.Equal(Verdict.Challenge, plain.Signals.Verdict);

        // With Refetch = true and Url, Convert refetches the page.
        ConversionResult refetchedText = HtmlConverter.Convert(
            Challenge,
            new ConvertOptions { Url = "https://example.com/" },
            new FetchOptions { Refetch = true, MaxRequests = 1 },
            DummyKey);
        Assert.Equal(SourceKind.Oxylabs, refetchedText.Source.Kind);
        Assert.Equal(Verdict.Ok, refetchedText.Signals.Verdict);
        Assert.Contains("# The museum opens its new wing", refetchedText.Markdown, StringComparison.Ordinal);

        // ConvertBytes also supports refetching.
        ConversionResult refetchedBytes = HtmlConverter.ConvertBytes(
            Encoding.UTF8.GetBytes(Challenge),
            new ConvertOptions { Url = "https://example.com/" },
            new FetchOptions { Refetch = true, MaxRequests = 1 },
            DummyKey);
        Assert.Equal(SourceKind.Oxylabs, refetchedBytes.Source.Kind);
        Assert.Equal(Verdict.Ok, refetchedBytes.Signals.Verdict);

        // With Refetch = true and no Url, the warning names the .NET property "Url".
        ConversionResult noUrl = HtmlConverter.Convert(
            Challenge,
            fetch: new FetchOptions { Refetch = true },
            apiKey: DummyKey);
        ConversionWarning noUrlWarning = Assert.Single(noUrl.Warnings, w => w.Code == "fallback_no_url");
        Assert.Contains("(Url)", noUrlWarning.Message, StringComparison.Ordinal);

        // With Refetch = true and no key, returns warning without throwing.
        ConversionResult noKey = HtmlConverter.Convert(
            Challenge,
            new ConvertOptions { Url = "https://example.com/" },
            new FetchOptions { Refetch = true });
        ConversionWarning noKeyWarning = Assert.Single(noKey.Warnings, w => w.Code == "fallback_not_configured");
        Assert.Contains("OXYLABS_WEB_API_KEY", noKeyWarning.Message, StringComparison.Ordinal);
    }

    internal static void ProbeBadOptionsOrUrl()
    {
        ConversionException badReq = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl(
                "https://example.com/",
                fetch: new FetchOptions { MaxRequests = 4 },
                apiKey: DummyKey));
        Assert.Equal(ErrorCode.InvalidOption, badReq.ErrorCode);

        ConversionException localUrl = Assert.Throws<ConversionException>(
            () => HtmlConverter.ConvertUrl("http://localhost:3000/", apiKey: DummyKey));
        Assert.Equal(ErrorCode.InvalidUrl, localUrl.ErrorCode);
    }

    private static void RunProbe(
        string probeName,
        string baseUrl,
        IReadOnlyDictionary<string, string>? extraEnv = null)
    {
        string tempDir = Path.Combine(Path.GetTempPath(), $"htm-dotnet-fetch-{Guid.NewGuid():N}");
        Directory.CreateDirectory(tempDir);
        try
        {
            DirectoryInfo? current = new(tempDir);
            while (current is not null)
            {
                Assert.False(
                    File.Exists(Path.Combine(current.FullName, ".env")),
                    $"Unexpected .env file found in ancestor directory '{current.FullName}'.");
                current = current.Parent;
            }

            ProcessStartInfo psi = LibraryLoadTests.CreateChildProbeProcess(probeName);
            psi.WorkingDirectory = tempDir;

            foreach (string name in ClearedVariables)
            {
                psi.Environment.Remove(name);
            }

            psi.Environment["OXYLABS_BASE_URL"] = baseUrl;

            if (extraEnv is not null)
            {
                foreach (KeyValuePair<string, string> entry in extraEnv)
                {
                    psi.Environment[entry.Key] = entry.Value;
                }
            }

            (int exitCode, string combined) = LibraryLoadTests.RunChild(psi);
            Assert.True(exitCode == 0, $"{probeName} failed (exit {exitCode}):\n{combined}");
            Assert.DoesNotContain(DummyKey, combined, StringComparison.Ordinal);
        }
        finally
        {
            try
            {
                Directory.Delete(tempDir, recursive: true);
            }
            catch (IOException)
            {
            }
        }
    }
}
