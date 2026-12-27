# html-to-markdown-converter for .NET

[![NuGet](https://img.shields.io/nuget/v/Oxylabs.HtmlToMarkdownConverter?label=NuGet&color=007ec6)]()
![.NET 10 or later](https://img.shields.io/badge/.NET-10%2B-007ec6)
![Native AOT compatible](https://img.shields.io/badge/Native%20AOT-compatible-007ec6)
![No dependencies](https://img.shields.io/badge/dependencies-none-007ec6)
[![License: MIT or Apache-2.0](https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6)](#license)
[![Oxylabs on Discord](https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white)](https://discord.gg/Pds3gBmKMH)

**Clean Markdown from web pages in milliseconds.**

For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.

- Converts pages in milliseconds, in parallel threads
- Keeps the main content (`Mode.Llm`) or the whole page (`Mode.Full`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- Nullable-annotated; works with trimming and Native AOT
- No dependencies

## Install

```sh
dotnet add package Oxylabs.HtmlToMarkdownConverter
```

.NET 10 or later. The native library for Linux, macOS and Windows comes with the package ([platforms](#platforms)).

## Quick start

```csharp
using Oxylabs.HtmlToMarkdownConverter;

string html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>";

ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions { Url = "https://example.com/" });
Console.WriteLine(result);                   // the Markdown
Console.WriteLine(result.Metadata.Title);    // the title
Console.WriteLine(result.Signals.Verdict);   // Ok, Thin, Challenge, …
Console.WriteLine(result.TokenCount);        // estimated tokens

ConversionResult whole = HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full });   // the whole page
```

- `Convert` takes a `string` (a lone surrogate becomes U+FFFD); `ConvertBytes` takes bytes in any encoding.
- `Url` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

| Name | What it does |
|---|---|
| `HtmlConverter.Convert(html, options?, fetch?, apiKey?)` | Converts HTML text; with `Refetch = true`, fetches a blocked page again |
| `HtmlConverter.ConvertBytes(html, options?, fetch?, apiKey?)` | Converts bytes, detecting their encoding |
| `HtmlConverter.ConvertUrl(url, options?, fetch?, apiKey?)` | Fetches a URL through the Oxylabs Web API and converts it |
| `ConvertOptions`, `FetchOptions` | The options ([below](#options)), immutable records |
| `Mode`, `LinkMode`, `ImageMode` | The options' values |
| `ConversionResult` | The result's type, returned by every method ([properties](#results)) |
| `PageMetadata`, `PageSignals`, `Verdict`, `SignalReason`, `ConversionWarning`, `ConversionSource`, `SourceKind` | Types of the result's parts |
| `ConversionException`, `ErrorCode` | The conversion's error, with a stable `Code` |

## Platforms

| Platform | Runtime identifiers |
|---|---|
| Linux, glibc 2.34+ | `linux-x64`, `linux-arm64` |
| Linux, musl (Alpine) | `linux-musl-x64`, `linux-musl-arm64` |
| macOS | `osx-x64`, `osx-arm64` |
| Windows | `win-x64`, `win-arm64` |

On Windows, the native library needs Microsoft's Visual C++ Redistributable, which most systems already have ([download](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)).

The library is loaded from `runtimes/<rid>/native/`, or from the app's folder when the app is published for one platform, as a single file or with Native AOT; never from the current folder. `HTM_LIBRARY_PATH`, an absolute path, names another `libhtm.so`, `libhtm.dylib` or `htm.dll` to load instead.

## Options

Leave a property out, or `null`, for the default.

| `ConvertOptions` | Values | `Llm` default | `Full` default |
|---|---|---|---|
| `Mode` | `Mode.Llm`, `Mode.Full` | | |
| `Url` | the page's absolute `http(s)` URL | none | none |
| `Charset` | encoding for `ConvertBytes`, such as `"windows-1251"` | detected | detected |
| `HttpStatus` | the page's HTTP status (100-599) | none | none |
| `Links` | `LinkMode.Keep`, `LinkMode.Clean` (no tracking or in-page links), `LinkMode.Text` | `Clean` | `Keep` |
| `Images` | `ImageMode.Keep`, `ImageMode.WithAlt`, `ImageMode.Alt`, `ImageMode.Drop` | `Alt` | `Keep` |
| `MetadataHeader` | title, description and URL as YAML front matter | `true` | `false` |
| `MaxTokens` | cut `Llm` output to fit this many tokens (1 or more) | none | none |
| `MaxInputBytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `MaxDepth` | deepest nesting kept, 1 to 1024 | 512 | 512 |

| `FetchOptions` | Values | Default |
|---|---|---|
| `Refetch` | fetch `Url` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `false` |
| `JsRender` | render JavaScript on every request (`true`) or never (`false`) | when needed |
| `Location` | fetch from this country, such as `"DE"` | none |
| `MaxRequests` | most requests per call, 1 to 3 | 3 |

`FetchOptions` apply only with `Refetch = true` or in `ConvertUrl`, which ignores `Refetch`. `ConvertUrl` uses the fetched page's URL and status instead of `Url` and `HttpStatus`; `Charset` applies to the fetched page.

> **Warning:** On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `MaxInputBytes` with care.

### `Mode`

`Mode.Llm` for articles, docs, product pages, listings, forums and tables. `Mode.Full` also keeps navigation and footers.

### `Links` and `Images`

On this HTML:

```csharp
string html = """
    <main><h1>New wing</h1>
    <p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>
    <p><img src="https://example.com/wing.jpg" alt="The new wing"></p>
    <p><img src="https://example.com/map.png"></p>
    <p>Opens on Saturday.</p></main>
    """;
ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions
{
    Mode = Mode.Full,
    Links = LinkMode.Clean,
    Images = ImageMode.WithAlt,
});
```

```text
LinkMode.Keep       Read the [announcement](https://example.com/news?utm_source=feed&page=2).
LinkMode.Clean      Read the [announcement](https://example.com/news?page=2).
LinkMode.Text       Read the announcement.

ImageMode.Keep      ![The new wing](https://example.com/wing.jpg)
                    ![](https://example.com/map.png)
ImageMode.WithAlt   ![The new wing](https://example.com/wing.jpg)
ImageMode.Alt       The new wing
ImageMode.Drop      (nothing)
```

### `MetadataHeader`

Adds YAML front matter (on by default in `Mode.Llm`):

```csharp
string html = """
    <title>New wing</title><meta name="description" content="Opens on Saturday.">
    <main><h1>New wing</h1><p>Opens on Saturday.</p></main>
    """;
ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions { Url = "https://example.com/" });
```

```text
---
title: "New wing"
description: "Opens on Saturday."
source: "https://example.com/"
---
```

### `MaxTokens`

Cuts after the last whole block that fits (inside the first block if it alone is too long; a list or table that does not fit keeps its first whole items or rows) and sets `Truncated`. With a small budget, the front matter (title, description, URL) is left out unless the first block of content fits too:

```csharp
string html = """
    <main><h1>New wing</h1>
    <p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>
    <p>Tickets go on sale in March and cost twelve euros for adults.</p>
    <p>Children under twelve enter free of charge with an adult.</p></main>
    """;
ConversionResult result = HtmlConverter.Convert(html, new ConvertOptions { MaxTokens = 30, MetadataHeader = false });
Console.WriteLine(result.Truncated);   // True
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

Every method returns a `ConversionResult`:

- `Markdown`, also `result.ToString()`
- `Mode`: `Mode.Llm` or `Mode.Full`
- `Metadata`: `Title`, `Description`, `Language`, `CanonicalUrl`, `Url`, `OpenGraph`, `JsonLd` (as `JsonElement`; `GetRawText()` gives the text as the page has it)
- `Signals`: `Verdict`, `Refetch`, `VisibleTextChars`, `Reasons`
- `Warnings`, each with a stable `Code`, a `Message` and a `Count`
- `TokenCount` of the Markdown (an estimate, method `Tokenizer`), and `Truncated`
- `Source`: where the HTML came from: `Kind` (`SourceKind.Input` or `SourceKind.Oxylabs`), `FinalUrl`, `RequestId`, `Requests`
- `SchemaVersion`: the version of the result's shape

`result.ToJson()` is the whole result as JSON, the same in every language ([schema](../../schema/result.schema.json)). The result keeps the native library's copy of itself for this until the garbage collector frees it.

### Errors

Every error is a `ConversionException` with an `ErrorCode` and the same code as a string in `Code`:

- `InvalidOption`: `invalid_option`
- `InputTooLarge`: `input_too_large`
- `BinaryInput`: `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted
- When fetching: `FallbackNotConfigured`, `InvalidUrl`, `OxylabsApiError`, `OxylabsTimeout`, `NetworkError`, `RequestLimitReached`
- `InternalError` and `InvalidArgument`: a bug; please report it

For `OxylabsApiError`, `HttpStatus` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed); it is `null` for other errors. A `null` argument is an `ArgumentNullException`. A native library that cannot be loaded is a `DllNotFoundException`, and one of another version an `InvalidOperationException`, from the first call and every later one.

```csharp
try
{
    HtmlConverter.Convert(html, new ConvertOptions { MaxInputBytes = 1024 });
}
catch (ConversionException error) when (error.ErrorCode == ErrorCode.InputTooLarge)
{
    Console.Error.WriteLine($"{error.Code}: {error.Message}");
}
```

## Blocked and empty pages

`result.Signals` says whether the HTML is the page's content:

- `Verdict`: `Ok`, `Thin`, `Empty`, `JsShell`, `Challenge` (a verification page), `AccessDenied`, `RateLimited` or `ErrorPage`
- `Refetch`: true for `Empty`, `JsShell`, `Challenge`, `AccessDenied` and `RateLimited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> **Tip:** Pass the HTTP status (`HttpStatus`) when you have it: with 403, a page is `AccessDenied`, or `Challenge` if it asks for a check; 429 is `RateLimited`, 404 `ErrorPage`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `apiKey`.

> **Tip:** Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```csharp
// Refetch if the HTML is not the page's content.
ConversionResult result = HtmlConverter.Convert(
    html,
    new ConvertOptions { Url = "https://sandbox.oxylabs.io/products/1" },
    new FetchOptions { Refetch = true });
Console.WriteLine(result.Source.Kind);   // Oxylabs when it was fetched, Input otherwise

// Or fetch a URL directly.
ConversionResult page = HtmlConverter.ConvertUrl("https://sandbox.oxylabs.io/products/1");
```

- At most 3 requests per call (`MaxRequests`). Error pages (404, 500) are never refetched.
- A failed fetch is a warning in `Convert` and `ConvertBytes` (you get your HTML's conversion) and an error in `ConvertUrl`.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass `apiKey` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `apiKey`, `OXYLABS_BASE_URL` counts only from the environment. Set them before the program starts: on Linux and macOS, the native library does not see changes made with `Environment.SetEnvironmentVariable`. More in the [fetching guide](../../docs/fetch.md).

## Threads

- Every method is thread-safe, so threads convert in parallel.
- The methods are synchronous: from async code or a UI thread, call them with `Task.Run`.
- A started conversion cannot be stopped, so a service that needs a hard time limit should convert untrusted pages in a separate process.

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [The package on NuGet]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
