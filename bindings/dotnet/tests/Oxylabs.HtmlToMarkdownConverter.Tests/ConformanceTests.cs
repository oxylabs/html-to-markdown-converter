using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Oxylabs.HtmlToMarkdownConverter.Native;
using Xunit;

namespace Oxylabs.HtmlToMarkdownConverter.Tests;

public sealed class ConformanceTests
{
    private static readonly Lazy<string> FixturesCasesDir = new(FindFixturesCasesDirectory);

    public static TheoryData<string, string, string> FixtureCases()
    {
        var data = new TheoryData<string, string, string>();
        string casesDir = FixturesCasesDir.Value;
        if (!Directory.Exists(casesDir))
        {
            return data;
        }

        string[] groupDirs = Directory.GetDirectories(casesDir);
        Array.Sort(groupDirs, StringComparer.Ordinal);
        foreach (string groupDir in groupDirs)
        {
            string groupName = Path.GetFileName(groupDir);
            string[] caseDirs = Directory.GetDirectories(groupDir);
            Array.Sort(caseDirs, StringComparer.Ordinal);
            foreach (string caseDir in caseDirs)
            {
                string caseJsonPath = Path.Combine(caseDir, "case.json");
                if (!File.Exists(caseJsonPath))
                {
                    continue;
                }

                using JsonDocument doc = JsonDocument.Parse(File.ReadAllText(caseJsonPath, Encoding.UTF8));
                string id = doc.RootElement.GetProperty("id").GetString()!;
                foreach (JsonElement modeEl in doc.RootElement.GetProperty("modes").EnumerateArray())
                {
                    string mode = modeEl.GetString()!;
                    data.Add($"{groupName}/{id}/{mode}", caseDir, mode);
                }
            }
        }

        return data;
    }

    [Fact]
    public void FixtureCasesAreDiscovered()
    {
        // Guard against silently passing when fixture discovery finds zero cases.
        TheoryData<string, string, string> cases = FixtureCases();
        Assert.True(cases.Count > 900, $"Expected > 900 fixture cases, found {cases.Count} in '{FixturesCasesDir.Value}'.");
    }

    [Theory]
    [MemberData(nameof(FixtureCases))]
    public void FixtureCaseMatchesExpected(string caseName, string caseDir, string modeName)
    {
        using JsonDocument doc = JsonDocument.Parse(
            File.ReadAllText(Path.Combine(caseDir, "case.json"), Encoding.UTF8));
        JsonElement root = doc.RootElement;

        string inputFile = root.GetProperty("input").GetString()!;
        string inputKind = root.GetProperty("input_kind").GetString()!;
        byte[] rawBytes = File.ReadAllBytes(Path.Combine(caseDir, inputFile));

        ConvertOptions options = ParseOptions(root.GetProperty("options"), modeName);
        JsonElement expect = root.GetProperty("expect").GetProperty(modeName);

        if (expect.TryGetProperty("error", out JsonElement expectedErrorEl))
        {
            string expectedError = expectedErrorEl.GetString()!;
            ConversionException caught = Assert.Throws<ConversionException>(() => RunCase(inputKind, rawBytes, options));
            Assert.True(
                string.Equals(expectedError, caught.Code, StringComparison.Ordinal),
                $"{caseName}: expected error '{expectedError}', got '{caught.Code}' ({caught.Message})");
            return;
        }

        ConversionResult result = RunCase(inputKind, rawBytes, options);

        string expectedMarkdownFile = expect.GetProperty("markdown").GetString()!;
        string expectedMarkdown = File.ReadAllText(Path.Combine(caseDir, expectedMarkdownFile), Encoding.UTF8);
        Assert.True(
            string.Equals(expectedMarkdown, result.Markdown, StringComparison.Ordinal),
            $"{caseName}: Markdown mismatch.\nExpected ({expectedMarkdown.Length} chars):\n{expectedMarkdown}\nActual ({result.Markdown.Length} chars):\n{result.Markdown}");

        if (expect.TryGetProperty("result", out JsonElement expectedResultFileEl))
        {
            string expectedResultPath = Path.Combine(caseDir, expectedResultFileEl.GetString()!);
            JsonNode expectedNode = JsonNode.Parse(File.ReadAllText(expectedResultPath, Encoding.UTF8))!;

            // Verify both the typed C# model projection and the canonical JSON form.
            JsonNode typedNode = ProjectTypedResult(result);
            AssertSubset(expectedNode, typedNode, $"{caseName} (typed)");

            JsonNode rawNode = JsonNode.Parse(result.ToJson())!;
            AssertSubset(expectedNode, rawNode, $"{caseName} (json)");
        }
    }

    [Theory]
    [MemberData(nameof(FixtureCases))]
    public void FixtureCaseFieldsEqualTheLibrarysJson(string caseName, string caseDir, string modeName)
    {
        using JsonDocument doc = JsonDocument.Parse(
            File.ReadAllText(Path.Combine(caseDir, "case.json"), Encoding.UTF8));
        JsonElement root = doc.RootElement;
        string inputKind = root.GetProperty("input_kind").GetString()!;
        byte[] rawBytes = File.ReadAllBytes(Path.Combine(caseDir, root.GetProperty("input").GetString()!));
        ConvertOptions options = ParseOptions(root.GetProperty("options"), modeName);
        if (root.GetProperty("expect").GetProperty(modeName).TryGetProperty("error", out _))
        {
            return;
        }

        string expected = LibraryJson(inputKind, rawBytes, options);
        ConversionResult result = RunCase(inputKind, rawBytes, options);

        Assert.Equal(expected, result.ToJson());
        var deep = new JsonDocumentOptions { MaxDepth = 256 };
        JsonNode expectedNode = JsonNode.Parse(expected, documentOptions: deep)!;
        JsonNode typedNode = ProjectTypedResult(result);
        Assert.True(
            JsonNode.DeepEquals(expectedNode, typedNode),
            $"{caseName}: typed result differs from the library's JSON.\nExpected: {expected}\nActual: {typedNode.ToJsonString()}");

        using JsonDocument expectedDoc = JsonDocument.Parse(expected, deep);
        JsonElement blocks = expectedDoc.RootElement.GetProperty("metadata").GetProperty("json_ld");
        Assert.Equal(blocks.GetArrayLength(), result.Metadata.JsonLd.Count);
        for (int i = 0; i < result.Metadata.JsonLd.Count; i++)
        {
            Assert.Equal(blocks[i].GetRawText(), result.Metadata.JsonLd[i].GetRawText());
        }
    }

    /// <summary>The result JSON of the same conversion, straight from the C library.</summary>
    private static unsafe string LibraryJson(string inputKind, byte[] rawBytes, ConvertOptions options)
    {
        NativeMethods.EnsureInitialized();
        byte[] input = inputKind == "text" ? Encoding.UTF8.GetBytes(Encoding.UTF8.GetString(rawBytes)) : rawBytes;
        byte[] optionsJson = NativeJson.SerializeOptions(options)!;
        ReadOnlySpan<byte> fallbackJson = NativeJson.DefaultFallbackJson;
        fixed (byte* inputPtr = input)
        fixed (byte* optionsPtr = optionsJson)
        fixed (byte* fallbackPtr = fallbackJson)
        {
            using SafeHtmResultHandle handle = inputKind == "text"
                ? NativeMethods.Convert(inputPtr, (nuint)input.Length, optionsPtr, (nuint)optionsJson.Length, fallbackPtr, (nuint)fallbackJson.Length, null, 0)
                : NativeMethods.ConvertBytes(inputPtr, (nuint)input.Length, optionsPtr, (nuint)optionsJson.Length, fallbackPtr, (nuint)fallbackJson.Length, null, 0);
            byte* json = NativeMethods.ResultJson(handle, out nuint length);
            Assert.True(json is not null, "the library gave no result JSON");
            return Encoding.UTF8.GetString(json, (int)length);
        }
    }

    private static ConversionResult RunCase(string inputKind, byte[] rawBytes, ConvertOptions options) =>
        inputKind switch
        {
            "bytes" => HtmlConverter.ConvertBytes(rawBytes, options),
            "text" => HtmlConverter.Convert(Encoding.UTF8.GetString(rawBytes), options),
            _ => throw new InvalidOperationException($"Unsupported fixture input_kind '{inputKind}'."),
        };

    private static ConvertOptions ParseOptions(JsonElement optionsEl, string modeName)
    {
        Mode mode = modeName switch
        {
            "llm" => Mode.Llm,
            "full" => Mode.Full,
            _ => throw new InvalidOperationException($"Unknown fixture mode '{modeName}'."),
        };

        string? url = null;
        string? charset = null;
        int? httpStatus = null;
        LinkMode? links = null;
        ImageMode? images = null;
        bool? metadataHeader = null;
        long? maxTokens = null;
        long? maxInputBytes = null;
        int? maxDepth = null;

        foreach (JsonProperty prop in optionsEl.EnumerateObject())
        {
            if (prop.Value.ValueKind == JsonValueKind.Null)
            {
                continue;
            }

            switch (prop.Name)
            {
                case "mode":
                    mode = prop.Value.GetString() switch
                    {
                        "llm" => Mode.Llm,
                        "full" => Mode.Full,
                        string other => throw new InvalidOperationException($"Unknown mode '{other}'."),
                        null => mode,
                    };
                    break;
                case "url":
                    url = prop.Value.GetString();
                    break;
                case "charset":
                    charset = prop.Value.GetString();
                    break;
                case "http_status":
                    httpStatus = prop.Value.GetInt32();
                    break;
                case "links":
                    links = prop.Value.GetString() switch
                    {
                        "keep" => LinkMode.Keep,
                        "clean" => LinkMode.Clean,
                        "text" => LinkMode.Text,
                        string other => throw new InvalidOperationException($"Unknown links value '{other}'."),
                        null => null,
                    };
                    break;
                case "images":
                    images = prop.Value.GetString() switch
                    {
                        "keep" => ImageMode.Keep,
                        "with_alt" => ImageMode.WithAlt,
                        "alt" => ImageMode.Alt,
                        "drop" => ImageMode.Drop,
                        string other => throw new InvalidOperationException($"Unknown images value '{other}'."),
                        null => null,
                    };
                    break;
                case "metadata_header":
                    metadataHeader = prop.Value.GetBoolean();
                    break;
                case "max_tokens":
                    maxTokens = prop.Value.GetInt64();
                    break;
                case "max_input_bytes":
                    maxInputBytes = prop.Value.GetInt64();
                    break;
                case "max_depth":
                    maxDepth = prop.Value.GetInt32();
                    break;
                default:
                    throw new InvalidOperationException($"Unmapped fixture option '{prop.Name}'.");
            }
        }

        return new ConvertOptions
        {
            Mode = mode,
            Url = url,
            Charset = charset,
            HttpStatus = httpStatus,
            Links = links,
            Images = images,
            MetadataHeader = metadataHeader,
            MaxTokens = maxTokens,
            MaxInputBytes = maxInputBytes,
            MaxDepth = maxDepth,
        };
    }

    private static JsonObject ProjectTypedResult(ConversionResult result)
    {
        var openGraph = new JsonObject();
        foreach (KeyValuePair<string, IReadOnlyList<string>> entry in result.Metadata.OpenGraph)
        {
            var values = new JsonArray();
            foreach (string v in entry.Value)
            {
                values.Add(v);
            }

            openGraph[entry.Key] = values;
        }

        var jsonLd = new JsonArray();
        foreach (JsonElement block in result.Metadata.JsonLd)
        {
            jsonLd.Add(JsonNode.Parse(block.GetRawText(), documentOptions: new JsonDocumentOptions { MaxDepth = 256 }));
        }

        var reasons = new JsonArray();
        foreach (SignalReason reason in result.Signals.Reasons)
        {
            reasons.Add(new JsonObject
            {
                ["code"] = reason.Code,
                ["detail"] = reason.Detail,
            });
        }

        var warnings = new JsonArray();
        foreach (ConversionWarning warning in result.Warnings)
        {
            warnings.Add(new JsonObject
            {
                ["code"] = warning.Code,
                ["message"] = warning.Message,
                ["count"] = warning.Count,
            });
        }

        return new JsonObject
        {
            ["schema_version"] = result.SchemaVersion,
            ["mode"] = result.Mode == Mode.Llm ? "llm" : "full",
            ["markdown"] = result.Markdown,
            ["metadata"] = new JsonObject
            {
                ["title"] = result.Metadata.Title,
                ["description"] = result.Metadata.Description,
                ["language"] = result.Metadata.Language,
                ["canonical_url"] = result.Metadata.CanonicalUrl,
                ["url"] = result.Metadata.Url,
                ["open_graph"] = openGraph,
                ["json_ld"] = jsonLd,
            },
            ["signals"] = new JsonObject
            {
                ["verdict"] = FormatVerdict(result.Signals.Verdict),
                ["refetch"] = result.Signals.Refetch,
                ["visible_text_chars"] = result.Signals.VisibleTextChars,
                ["reasons"] = reasons,
            },
            ["warnings"] = warnings,
            ["token_count"] = result.TokenCount,
            ["tokenizer"] = result.Tokenizer,
            ["truncated"] = result.Truncated,
            ["source"] = new JsonObject
            {
                ["kind"] = result.Source.Kind == SourceKind.Input ? "input" : "oxylabs",
                ["final_url"] = result.Source.FinalUrl,
                ["request_id"] = result.Source.RequestId,
                ["requests"] = result.Source.Requests,
            },
        };
    }

    private static string FormatVerdict(Verdict verdict) => verdict switch
    {
        Verdict.Ok => "ok",
        Verdict.Thin => "thin",
        Verdict.Empty => "empty",
        Verdict.JsShell => "js_shell",
        Verdict.Challenge => "challenge",
        Verdict.AccessDenied => "access_denied",
        Verdict.RateLimited => "rate_limited",
        Verdict.ErrorPage => "error_page",
        _ => throw new ArgumentOutOfRangeException(nameof(verdict)),
    };

    private static void AssertSubset(JsonNode? expected, JsonNode? actual, string path)
    {
        if (expected is null)
        {
            Assert.True(actual is null, $"{path}: expected null, got {actual?.ToJsonString()}");
            return;
        }

        if (expected is JsonObject expectedObj)
        {
            JsonObject actualObj = Assert.IsType<JsonObject>(actual);
            foreach (KeyValuePair<string, JsonNode?> kv in expectedObj)
            {
                Assert.True(actualObj.ContainsKey(kv.Key), $"{path}.{kv.Key} is missing");
                AssertSubset(kv.Value, actualObj[kv.Key], $"{path}.{kv.Key}");
            }

            return;
        }

        if (expected is JsonArray expectedArr)
        {
            JsonArray actualArr = Assert.IsType<JsonArray>(actual);
            Assert.True(
                expectedArr.Count == actualArr.Count,
                $"{path}: expected {expectedArr.Count} items, got {actualArr.Count} ({actualArr.ToJsonString()})");
            for (int i = 0; i < expectedArr.Count; i++)
            {
                AssertSubset(expectedArr[i], actualArr[i], $"{path}[{i}]");
            }

            return;
        }

        Assert.True(
            JsonNode.DeepEquals(expected, actual),
            $"{path}: expected {expected.ToJsonString()}, got {actual?.ToJsonString() ?? "null"}");
    }

    private static string FindFixturesCasesDirectory()
    {
        string? envRepo = Environment.GetEnvironmentVariable("HTM_REPOSITORY");
        if (!string.IsNullOrEmpty(envRepo))
        {
            return Path.Combine(envRepo, "fixtures", "cases");
        }

        DirectoryInfo? dir = new(AppContext.BaseDirectory);
        while (dir is not null)
        {
            string candidate = Path.Combine(dir.FullName, "fixtures", "cases");
            if (Directory.Exists(candidate))
            {
                return candidate;
            }

            dir = dir.Parent;
        }

        throw new DirectoryNotFoundException(
            $"Could not locate fixtures/cases starting from '{AppContext.BaseDirectory}'. Set HTM_REPOSITORY to the repository root.");
    }
}
