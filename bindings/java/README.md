<h1 align="center">html-to-markdown-converter for Java</h1>

<p align="center">
  <a href=""><img src="https://img.shields.io/maven-central/v/com.oxylabs/html-to-markdown-converter?label=Maven%20Central&color=007ec6" alt="Maven Central"></a>
  <img src="https://img.shields.io/badge/Java-17%2B-007ec6" alt="Java 17 or later">
  <img src="https://img.shields.io/badge/dependencies-none-007ec6" alt="No dependencies">
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white" alt="Oxylabs on Discord"></a>
</p>

<h3 align="center">Clean Markdown from web pages in milliseconds.</h3>

<p align="center">For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.</p>

---

- Converts pages in milliseconds, in parallel threads
- Keeps the main content (`Mode.LLM`) or the whole page (`Mode.FULL`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- One JAR for every platform, with no dependencies

## Install

Maven:

```xml
<dependency>
    <groupId>com.oxylabs</groupId>
    <artifactId>html-to-markdown-converter</artifactId>
    <version>0.1.0</version>
</dependency>
```

Gradle:

```kotlin
implementation("com.oxylabs:html-to-markdown-converter:0.1.0")
```

Java 17 or later. The native library for Linux, macOS and Windows comes in the JAR ([platforms](#platforms)).

## Quick start

```java
import com.oxylabs.htmltomarkdown.*;

String html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>";

ConversionResult result = HtmlToMarkdown.convert(html,
        ConvertOptions.builder().url("https://example.com/").build());
System.out.println(result.markdown());                       // the Markdown
System.out.println(result.metadata().title().orElse(""));    // the title
System.out.println(result.signals().verdict());              // OK, THIN, CHALLENGE, …
System.out.println(result.tokenCount());                     // estimated tokens

ConversionResult whole = HtmlToMarkdown.convert(html,
        ConvertOptions.builder().mode(Mode.FULL).build());   // the whole page
```

- `convert` takes a `String` (a lone surrogate becomes U+FFFD); `convertBytes` takes bytes in any encoding.
- `url` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

| Name | What it does |
|---|---|
| `HtmlToMarkdown.convert(html, options?)` | Converts HTML text; with `refetch(true)`, fetches a blocked page again |
| `HtmlToMarkdown.convertBytes(html, options?)` | Converts bytes, detecting their encoding |
| `HtmlToMarkdown.convertUrl(url, options?)` | Fetches a URL through the Oxylabs Web API and converts it |
| `ConvertOptions` | The options ([below](#options)), made with `ConvertOptions.builder()` |
| `Mode`, `LinkMode`, `ImageMode` | The options' values |
| `ConversionResult` | The result's type, returned by every method ([fields](#results)) |
| `PageMetadata`, `PageSignals`, `Verdict`, `SignalReason`, `ConversionWarning`, `ConversionSource`, `SourceKind` | Types of the result's parts |
| `ConversionException`, `ErrorCode` | The conversion's error, with a stable code |

## Platforms

| Platform | Architectures |
|---|---|
| Linux, glibc 2.34+ | x86-64, ARM64 |
| Linux, musl (Alpine) | x86-64, ARM64 |
| macOS | Intel, Apple silicon |
| Windows | x86-64, ARM64 |

On Windows, the native library uses Microsoft's Visual C++ runtime, which Java for Windows comes with.

### The native library

The first call writes the library to `html-to-markdown-converter/<version>/<platform>/` in the user's cache folder (`$XDG_CACHE_HOME` or `~/.cache` on Linux, `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows), checks its SHA-256 and loads it from there. That folder and every folder above it must be writable only by you (or the system). When another user can write one of them (a shared folder, or a program run as another user with your home folder), set one of these system properties:

| Property | What it does |
|---|---|
| `htm.jni.cache.dir` | A private folder to write the library to, instead of the cache folder |
| `htm.jni.library.path` | The absolute path of an `htmjni` library to load instead of the JAR's |

Java 24 and later warn when a library loads native code, and refuse it with `--illegal-native-access=deny` (the default in a later release). To allow it, start Java with `--enable-native-access=ALL-UNNAMED`, or `--enable-native-access=com.oxylabs.htmltomarkdown` on the module path.

## Options

Leave an option unset for the default.

| Builder method | Values | `LLM` default | `FULL` default |
|---|---|---|---|
| `mode` | `Mode.LLM`, `Mode.FULL` | | |
| `url` | the page's absolute `http(s)` URL | none | none |
| `charset` | encoding for `convertBytes`, such as `"windows-1251"` | detected | detected |
| `httpStatus` | the page's HTTP status (100-599) | none | none |
| `links` | `LinkMode.KEEP`, `LinkMode.CLEAN` (no tracking or in-page links), `LinkMode.TEXT` | `CLEAN` | `KEEP` |
| `images` | `ImageMode.KEEP`, `ImageMode.WITH_ALT`, `ImageMode.ALT`, `ImageMode.DROP` | `ALT` | `KEEP` |
| `metadataHeader` | title, description and URL as YAML front matter | `true` | `false` |
| `maxTokens` | cut `LLM` output to fit this many tokens (1 or more) | none | none |
| `maxInputBytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `maxDepth` | deepest nesting kept, 1 to 1024 | 512 | 512 |
| `refetch` | fetch `url` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `false` | `false` |
| `jsRender` | render JavaScript on every request (`true`) or never (`false`) | when needed | when needed |
| `location` | fetch from this country, such as `"DE"` | none | none |
| `maxRequests` | most requests per call, 1 to 3 | 3 | 3 |
| `apiKey` | the Oxylabs Web API key; `toString()` never shows it | `OXYLABS_WEB_API_KEY` | `OXYLABS_WEB_API_KEY` |

The fetch options, from `refetch` down, apply only with `refetch(true)` or in `convertUrl`, which ignores `refetch`. `convertUrl` uses the fetched page's URL and status instead of `url` and `httpStatus`; `charset` applies to the fetched page.

> [!WARNING]
> On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `maxInputBytes` with care.

### `mode`

`Mode.LLM` for articles, docs, product pages, listings, forums and tables. `Mode.FULL` also keeps navigation and footers.

### `links` and `images`

On this HTML:

```java
String html = """
        <main><h1>New wing</h1>
        <p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>
        <p><img src="https://example.com/wing.jpg" alt="The new wing"></p>
        <p><img src="https://example.com/map.png"></p>
        <p>Opens on Saturday.</p></main>
        """;
ConversionResult result = HtmlToMarkdown.convert(html, ConvertOptions.builder()
        .mode(Mode.FULL)
        .links(LinkMode.CLEAN)
        .images(ImageMode.WITH_ALT)
        .build());
```

```text
LinkMode.KEEP        Read the [announcement](https://example.com/news?utm_source=feed&page=2).
LinkMode.CLEAN       Read the [announcement](https://example.com/news?page=2).
LinkMode.TEXT        Read the announcement.

ImageMode.KEEP       ![The new wing](https://example.com/wing.jpg)
                     ![](https://example.com/map.png)
ImageMode.WITH_ALT   ![The new wing](https://example.com/wing.jpg)
ImageMode.ALT        The new wing
ImageMode.DROP       (nothing)
```

### `metadataHeader`

Adds YAML front matter (on by default in `Mode.LLM`):

```java
String html = """
        <title>New wing</title><meta name="description" content="Opens on Saturday.">
        <main><h1>New wing</h1><p>Opens on Saturday.</p></main>
        """;
ConversionResult result = HtmlToMarkdown.convert(html,
        ConvertOptions.builder().url("https://example.com/").build());
```

```text
---
title: "New wing"
description: "Opens on Saturday."
source: "https://example.com/"
---
```

### `maxTokens`

Cuts after the last whole block that fits (inside the first block if it alone is too long; a list or table that does not fit keeps its first whole items or rows) and sets `truncated()`. With a small budget, the front matter (title, description, URL) is left out unless the first block of content fits too:

```java
String html = """
        <main><h1>New wing</h1>
        <p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>
        <p>Tickets go on sale in March and cost twelve euros for adults.</p>
        <p>Children under twelve enter free of charge with an adult.</p></main>
        """;
ConversionResult result = HtmlToMarkdown.convert(html,
        ConvertOptions.builder().maxTokens(30).metadataHeader(false).build());
System.out.println(result.truncated());   // true
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

Every method returns a `ConversionResult`, a record:

- `markdown()`
- `mode()`: `Mode.LLM` or `Mode.FULL`
- `metadata()`: `title()`, `description()`, `language()`, `canonicalUrl()`, `url()` (each an `Optional`), `openGraph()`, `jsonLd()` (each block as JSON text)
- `signals()`: `verdict()`, `refetch()`, `visibleTextChars()`, `reasons()`
- `warnings()`, each with a stable `code()`, a `message()` and a `count()`
- `tokenCount()` of the Markdown (an estimate, method `tokenizer()`), and `truncated()`
- `source()`: where the HTML came from: `kind()` (`SourceKind.INPUT` or `SourceKind.OXYLABS`), `finalUrl()`, `requestId()`, `requests()`
- `schemaVersion()`: the version of the result's shape

Lists and maps are unmodifiable.

### Errors

Every error is a `ConversionException` (unchecked) with an `ErrorCode` in `code()` and the same code as a string in `codeName()`:

- `INVALID_OPTION`: `invalid_option`
- `INPUT_TOO_LARGE`: `input_too_large`
- `BINARY_INPUT`: `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted
- When fetching: `FALLBACK_NOT_CONFIGURED`, `INVALID_URL`, `OXYLABS_API_ERROR`, `OXYLABS_TIMEOUT`, `NETWORK_ERROR`, `REQUEST_LIMIT_REACHED`
- `INTERNAL_ERROR` and `INVALID_ARGUMENT`: a bug; please report it

For `OXYLABS_API_ERROR`, `httpStatus()` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed); it is empty for other errors. `null` HTML, bytes or URL is a `NullPointerException`. A native library that cannot be loaded is an `UnsatisfiedLinkError`, from the first call and every later one.

```java
try {
    HtmlToMarkdown.convert(html, ConvertOptions.builder().maxInputBytes(1024).build());
} catch (ConversionException error) {
    if (error.code() == ErrorCode.INPUT_TOO_LARGE) {
        System.err.println(error.codeName() + ": " + error.getMessage());
    }
}
```

## Blocked and empty pages

`result.signals()` says whether the HTML is the page's content:

- `verdict()`: `OK`, `THIN`, `EMPTY`, `JS_SHELL`, `CHALLENGE` (a verification page), `ACCESS_DENIED`, `RATE_LIMITED` or `ERROR_PAGE`
- `refetch()`: true for `EMPTY`, `JS_SHELL`, `CHALLENGE`, `ACCESS_DENIED` and `RATE_LIMITED`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> [!TIP]
> Pass the HTTP status (`httpStatus`) when you have it: with 403, a page is `ACCESS_DENIED`, or `CHALLENGE` if it asks for a check; 429 is `RATE_LIMITED`, 404 `ERROR_PAGE`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `apiKey`.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```java
// Refetch if the HTML is not the page's content.
ConversionResult result = HtmlToMarkdown.convert(html, ConvertOptions.builder()
        .url("https://sandbox.oxylabs.io/products/1")
        .refetch(true)
        .build());
System.out.println(result.source().kind());   // OXYLABS when it was fetched, INPUT otherwise

// Or fetch a URL directly.
ConversionResult page = HtmlToMarkdown.convertUrl("https://sandbox.oxylabs.io/products/1");
```

- At most 3 requests per call (`maxRequests`). Error pages (404, 500) are never refetched.
- A failed fetch is a warning in `convert` and `convertBytes` (you get your HTML's conversion) and an error in `convertUrl`.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass `apiKey` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `apiKey`, `OXYLABS_BASE_URL` counts only from the environment. More in the [fetching guide](../../docs/fetch.md).

## Threads

- Every method is thread-safe, so threads convert in parallel.
- A call blocks its thread until it is done.
- A started conversion cannot be stopped, so a service that needs a hard time limit should convert untrusted pages in a separate process.

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [The package on Maven Central]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
