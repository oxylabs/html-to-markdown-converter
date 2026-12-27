<h1 align="center">html-to-markdown-converter for PHP</h1>

<p align="center">
  <a href=""><img src="https://img.shields.io/packagist/v/oxylabs/html-to-markdown-converter?label=Packagist&color=007ec6" alt="Packagist"></a>
  <img src="https://img.shields.io/badge/PHP-8.3%2B-007ec6" alt="PHP 8.3 or later">
  <img src="https://img.shields.io/badge/needs-ext--ffi-007ec6" alt="Needs the FFI extension">
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white" alt="Oxylabs on Discord"></a>
</p>

<h3 align="center">Clean Markdown from web pages in milliseconds.</h3>

<p align="center">For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.</p>

---

- Converts pages in milliseconds, in native code
- Keeps the main content (`Mode::Llm`) or the whole page (`Mode::Full`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- Typed; needs only PHP's own FFI extension

## Install

```sh
composer require oxylabs/html-to-markdown-converter
```

PHP 8.3 or later with the FFI extension (`ext-ffi`). The native library for Linux, macOS and Windows comes with the package ([platforms](#platforms)).

### Enabling FFI

Check with `php -m | grep FFI`. If it is missing:

| System | How |
|---|---|
| Debian, Ubuntu | Part of `php8.x-common` in most releases; otherwise `apt install php8.x-ffi` |
| Alpine | `apk add php83-ffi` (or `php84-ffi`, and so on) |
| Fedora, RHEL | `dnf install php-ffi` |
| macOS (Homebrew) | Included |
| Windows | Included in the official builds: add `extension=ffi` to `php.ini` |
| Official Docker images (Debian) | `RUN apt-get update && apt-get install -y libffi-dev && docker-php-ext-install ffi` |
| Official Docker images (Alpine) | `RUN apk add --no-cache $PHPIZE_DEPS libffi-dev && docker-php-ext-install ffi` |

On the command line, that is all. On a web server (PHP-FPM, Apache), PHP allows FFI only in preloaded code by default: set `ffi.enable=true`, or [preload the package](#preloading).

### Preloading

Add to `php.ini` (OPcache must be enabled), and restart PHP after each update of the package:

```ini
opcache.enable=1
opcache.preload=/path/to/your/app/vendor/oxylabs/html-to-markdown-converter/preload.php
```

The path must have no spaces, quotes or non-ASCII characters; otherwise set `HTM_LIBRARY_PATH` to a copy of the library in a folder without them.

When PHP starts as root (as PHP-FPM does in the official Docker images), it does not load native libraries from `preload.php`. Let PHP load the library itself, from a header that `preload.php` prints:

```sh
php vendor/oxylabs/html-to-markdown-converter/preload.php --ffi-header > /path/to/htm-ffi.h
```

```ini
opcache.enable=1
opcache.preload=/path/to/your/app/vendor/oxylabs/html-to-markdown-converter/preload.php
opcache.preload_user=www-data
ffi.preload=/path/to/htm-ffi.h
```

The header holds the library's absolute path: write it again after updating the package or moving the app. PHP loads that library as root, so the header, the package's `lib/` folder and the folders above them must not be writable by the user PHP runs requests as (here `www-data`).

## Quick start

```php
use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\Mode;

$html = '<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>';

$result = HtmlToMarkdown::convert($html, new ConvertOptions(url: 'https://example.com/'));
echo $result;                              // the Markdown
echo $result->metadata->title;             // the title
echo $result->signals->verdict->value;     // ok, thin, challenge, …
echo $result->tokenCount;                  // estimated tokens
$whole = HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full));   // the whole page
```

- `convert` takes UTF-8 text (invalid sequences become U+FFFD); `convertBytes` takes bytes in any encoding. Give it what `file_get_contents()` returns: `convert` may not recognize binary data.
- `url` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

Namespace `Oxylabs\HtmlToMarkdown`:

| Name | What it does |
|---|---|
| `HtmlToMarkdown::convert($html, $options)` | Converts HTML text; with `refetch: true`, fetches a blocked page again |
| `HtmlToMarkdown::convertBytes($html, $options)` | Converts bytes, detecting their encoding |
| `HtmlToMarkdown::convertUrl($url, $options)` | Fetches a URL through the Oxylabs Web API and converts it |
| `ConvertOptions` | The options ([below](#options)), as named arguments |
| `Mode`, `LinkMode`, `ImageMode` | The options' values |
| `ConversionResult` | The result's type, returned by every method ([properties](#results)) |
| `PageMetadata`, `PageSignals`, `Verdict`, `SignalReason`, `ConversionWarning`, `ConversionSource`, `SourceKind` | Types of the result's parts |
| `ConversionException`, `ErrorCode` | The conversion's error, with a stable code |
| `LibraryException` | The native library could not be loaded; the message says what to change |

## Platforms

| Platform | Architectures |
|---|---|
| Linux, glibc 2.34+ | x86-64, ARM64 |
| Linux, musl (Alpine) | x86-64, ARM64 |
| macOS | Intel, Apple silicon |
| Windows | x86-64 (also on ARM64 systems, where PHP itself runs emulated) |

On Windows, the native library needs Microsoft's Visual C++ Redistributable, which most systems already have ([download](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)).

`HTM_LIBRARY_PATH`, an absolute path, names a `libhtm.so`, `libhtm.dylib` or `htm.dll` to load instead of the package's own. With `preload.php`, it is read when PHP starts.

## Options

Leave an option out, or `null`, for the default.

| Option | Values | `Llm` default | `Full` default |
|---|---|---|---|
| `mode` | `Mode::Llm`, `Mode::Full` | | |
| `url` | the page's absolute `http(s)` URL | none | none |
| `charset` | encoding for `convertBytes`, such as `'windows-1251'` | detected | detected |
| `httpStatus` | the page's HTTP status (100-599) | none | none |
| `links` | `LinkMode::Keep`, `LinkMode::Clean` (no tracking or in-page links), `LinkMode::Text` | `Clean` | `Keep` |
| `images` | `ImageMode::Keep`, `ImageMode::WithAlt`, `ImageMode::Alt`, `ImageMode::Drop` | `Alt` | `Keep` |
| `metadataHeader` | title, description and URL as YAML front matter | `true` | `false` |
| `maxTokens` | cut `Llm` output to fit this many tokens (1 or more) | none | none |
| `maxInputBytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `maxDepth` | deepest nesting kept, 1 to 1024 | 512 | 512 |
| `refetch` | fetch `url` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `false` | `false` |
| `jsRender` | render JavaScript on every request (`true`) or never (`false`) | when needed | when needed |
| `location` | fetch from this country, such as `'DE'` | none | none |
| `maxRequests` | most requests per call, 1 to 3 | 3 | 3 |
| `apiKey` | the Oxylabs Web API key; kept out of dumps, JSON and stack traces | `OXYLABS_WEB_API_KEY` | `OXYLABS_WEB_API_KEY` |

The fetch options, from `refetch` down, apply only with `refetch: true` or in `convertUrl`, which ignores `refetch`. `convertUrl` uses the fetched page's URL and status instead of `url` and `httpStatus`; `charset` applies to the fetched page.

> [!WARNING]
> On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `maxInputBytes` with care.

### `mode`

`Mode::Llm` for articles, docs, product pages, listings, forums and tables. `Mode::Full` also keeps navigation and footers.

### `links` and `images`

On this HTML:

```php
use Oxylabs\HtmlToMarkdown\ImageMode;
use Oxylabs\HtmlToMarkdown\LinkMode;

$html = <<<'HTML'
    <main><h1>New wing</h1>
    <p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>
    <p><img src="https://example.com/wing.jpg" alt="The new wing"></p>
    <p><img src="https://example.com/map.png"></p>
    <p>Opens on Saturday.</p></main>
    HTML;
$result = HtmlToMarkdown::convert($html, new ConvertOptions(
    mode: Mode::Full,
    links: LinkMode::Clean,
    images: ImageMode::WithAlt,
));
```

```text
LinkMode::Keep       Read the [announcement](https://example.com/news?utm_source=feed&page=2).
LinkMode::Clean      Read the [announcement](https://example.com/news?page=2).
LinkMode::Text       Read the announcement.

ImageMode::Keep      ![The new wing](https://example.com/wing.jpg)
                     ![](https://example.com/map.png)
ImageMode::WithAlt   ![The new wing](https://example.com/wing.jpg)
ImageMode::Alt       The new wing
ImageMode::Drop      (nothing)
```

### `metadataHeader`

Adds YAML front matter (on by default in `Mode::Llm`):

```php
$html = <<<'HTML'
    <title>New wing</title><meta name="description" content="Opens on Saturday.">
    <main><h1>New wing</h1><p>Opens on Saturday.</p></main>
    HTML;
$result = HtmlToMarkdown::convert($html, new ConvertOptions(url: 'https://example.com/'));
```

```text
---
title: "New wing"
description: "Opens on Saturday."
source: "https://example.com/"
---
```

### `maxTokens`

Cuts after the last whole block that fits (inside the first block if it alone is too long; a list or table that does not fit keeps its first whole items or rows) and sets `truncated`. With a small budget, the front matter (title, description, URL) is left out unless the first block of content fits too:

```php
$html = <<<'HTML'
    <main><h1>New wing</h1>
    <p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>
    <p>Tickets go on sale in March and cost twelve euros for adults.</p>
    <p>Children under twelve enter free of charge with an adult.</p></main>
    HTML;
$result = HtmlToMarkdown::convert($html, new ConvertOptions(maxTokens: 30, metadataHeader: false));
var_dump($result->truncated);     // true
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

Every method returns a `ConversionResult` with readonly properties:

- `markdown`, also `(string) $result`
- `mode`: `Mode::Llm` or `Mode::Full`
- `metadata`: `title`, `description`, `language`, `canonicalUrl`, `url`, `openGraph`, `jsonLd` (each block as JSON text)
- `signals`: `verdict`, `refetch`, `visibleTextChars`, `reasons`
- `warnings`, each with a stable `code`, a `message` and a `count`
- `tokenCount` of the Markdown (an estimate, method `tokenizer`), and `truncated`
- `source`: where the HTML came from: `kind` (`SourceKind::Input` or `SourceKind::Oxylabs`), `finalUrl`, `requestId`, `requests`
- `schemaVersion`: the version of the result's shape

`$result->toJson()` is the whole result as JSON, the same in every language ([schema](../../schema/result.schema.json)); `json_encode()` writes the camelCase properties instead. The result keeps the native library's copy of itself for this until PHP destroys it.

### Errors

Every error is a `ConversionException` with an `ErrorCode` in `getErrorCode()` and the same code as a string in `getCodeName()`:

- `InvalidOption`: `invalid_option`
- `InputTooLarge`: `input_too_large`
- `BinaryInput`: `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted
- When fetching: `FallbackNotConfigured`, `InvalidUrl`, `OxylabsApiError`, `OxylabsTimeout`, `NetworkError`, `RequestLimitReached`
- `InternalError` and `InvalidArgument`: a bug; please report it

For `OxylabsApiError`, `getHttpStatus()` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed). `LibraryException` is separate: FFI is missing or not allowed, or the native library cannot be loaded.

```php
use Oxylabs\HtmlToMarkdown\ConversionException;
use Oxylabs\HtmlToMarkdown\ErrorCode;

try {
    HtmlToMarkdown::convert($html, new ConvertOptions(maxInputBytes: 1024));
} catch (ConversionException $error) {
    if ($error->getErrorCode() === ErrorCode::InputTooLarge) {
        error_log("{$error->getCodeName()}: {$error->getMessage()}");
    }
}
```

## Blocked and empty pages

`$result->signals` says whether the HTML is the page's content:

- `verdict`: `Ok`, `Thin`, `Empty`, `JsShell`, `Challenge` (a verification page), `AccessDenied`, `RateLimited` or `ErrorPage`
- `refetch`: true for `Empty`, `JsShell`, `Challenge`, `AccessDenied` and `RateLimited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> [!TIP]
> Pass the HTTP status (`httpStatus`) when you have it: with 403, a page is `AccessDenied`, or `Challenge` if it asks for a check; 429 is `RateLimited`, 404 `ErrorPage`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `apiKey`.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```php
// Refetch if the HTML is not the page's content.
$result = HtmlToMarkdown::convert($html, new ConvertOptions(
    url: 'https://sandbox.oxylabs.io/products/1',
    refetch: true,
));
echo $result->source->kind->value;   // oxylabs when it was fetched, input otherwise

// Or fetch a URL directly.
$page = HtmlToMarkdown::convertUrl('https://sandbox.oxylabs.io/products/1');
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

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `apiKey`, `OXYLABS_BASE_URL` counts only from the environment. `putenv()` changes them too. On a Windows server, PHP may load the library again for each request, and `HTM_OXYLABS_RATE_LIMIT` then starts again. More in the [fetching guide](../../docs/fetch.md).

## Processes

- A call blocks until it is done. For many pages at once, use several processes (for example `pcntl_fork()`): a library loaded before the fork works in each child.
- A started conversion cannot be stopped, so a service that needs a hard time limit should convert untrusted pages in a separate process.

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [The package on Packagist]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
