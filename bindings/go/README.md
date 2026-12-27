<div align="center">

<h1>html-to-markdown-converter for Go</h1>

<p>
  <a href=""><img src="https://img.shields.io/badge/Go-reference-007ec6" alt="Go Reference"></a>
  <img src="https://img.shields.io/badge/Go-1.26%2B-007ec6" alt="Go 1.26 or later">
  <img src="https://img.shields.io/badge/cgo-not%20needed-007ec6" alt="cgo not needed">
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white" alt="Oxylabs on Discord"></a>
</p>

<h3>Clean Markdown from web pages in milliseconds.</h3>

<p>For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.</p>

</div>

---

- Converts pages in milliseconds, in parallel goroutines
- Keeps the main content (`ModeLLM`) or the whole page (`ModeFull`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- Needs no cgo and no C compiler ([except on Alpine](#platform-notes)); the native library comes with the module

## Install

```sh
go get github.com/oxylabs/html-to-markdown-converter-go
```

Go 1.26 or later. The package's name is `htm`.

## Quick start

```go
package main

import (
	"fmt"
	"log"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

func main() {
	page := `<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>`
	res, err := htm.Convert(page, &htm.Options{URL: "https://example.com/"})
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(res)                 // the Markdown
	fmt.Println(res.Metadata.Title)  // the title
	fmt.Println(res.Signals.Verdict) // "ok", "thin", "challenge", ...
	fmt.Println(res.TokenCount)      // estimated tokens

	whole, err := htm.Convert(page, &htm.Options{Mode: htm.ModeFull}) // the whole page
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(whole)
}
```

- `Convert` takes a UTF-8 string (invalid sequences become U+FFFD); `ConvertBytes` takes bytes in any encoding.
- `URL` is optional: it makes links absolute, and refetching needs it.
- Pass `nil` instead of `*htm.Options` for the defaults.
- Broken HTML is never an error.

## API

| Name | What it does |
|---|---|
| `Convert(html, opts)` | Converts HTML text; with `Fetch.Refetch: true`, fetches a blocked page again |
| `ConvertBytes(html, opts)` | Converts bytes, detecting their encoding |
| `ConvertURL(url, opts)` | Fetches a URL through the Oxylabs Web API and converts it |
| `Load()` | Loads the native library now instead of on the first call, to fail early |
| `Options`, `Fetch`, `APIKey` | The options ([below](#options)); an `APIKey` prints and logs as `***` |
| `Mode`, `Links`, `Images` | The options' values (`ModeLLM`, `LinksClean`, …) |
| `Result` | The result's type, returned by every function ([fields](#results)) |
| `Metadata`, `Signals`, `Source`, `Warning`, `Reason` | Types of the result's parts |
| `Error`, `Code` | A conversion's or fetch's error, with a stable `Code` |
| `ErrInvalidOption`, `ErrInputTooLarge`, `ErrInvalidURL`, … | One value per error code, for `errors.Is` ([all](#errors)) |
| `ErrLibrary` | The native library could not be unpacked or loaded |

## Platforms

| Platform | Architectures |
|---|---|
| Linux, glibc 2.34+ | amd64, arm64 |
| Linux, musl (Alpine) | amd64, arm64 |
| macOS 12+ (as Go 1.26 programs need) | amd64, arm64 |
| Windows | amd64, arm64 |

### Platform notes

- **Alpine (musl):** programs built with `CGO_ENABLED=0` need glibc's `libdl.so.2`. Build with `CGO_ENABLED=1` (with `gcc` and `musl-dev`), install `gcompat`, or run on a glibc image. `HTM_LIBC=musl` or `HTM_LIBC=gnu` overrides the detection.
- **Static programs** (`-extldflags -static`, `scratch` or `distroless/static` images) are not supported: loading the library needs a dynamic loader.
- **Windows:** `htm.dll` needs Microsoft's Visual C++ Redistributable, which most systems already have ([download](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)).
- **macOS:** a program signed with the Hardened Runtime and library validation must allow loading `libhtm.dylib`, or sign it with the program's team identity.

### The native library

The module holds the compressed library of each platform. The first call (or `Load()`) unpacks the right one into `<UserCacheDir>/html-to-markdown-converter/<version>/<sha256[:16]>/`, checks its SHA-256 each time before loading it, and replaces a changed file. `UserCacheDir` is `$XDG_CACHE_HOME` or `$HOME/.cache` on Linux, `$HOME/Library/Caches` on macOS and `%LOCALAPPDATA%` on Windows. When it cannot be written on Unix, `<TempDir>/htm-<uid>` is used.

- That folder and every folder above it must be writable only by you (or the system): the library is loaded from there after the check. When another user can write one of them (a shared folder, or a program run as another user with your `HOME`, as `sudo` may keep it), point the variable above at a private folder.
- `HTM_LIBRARY_PATH` names a `libhtm.so`, `libhtm.dylib` or `htm.dll` to load instead, for example on a read-only or `noexec` file system. Like `LD_LIBRARY_PATH`, it loads any native code it names.
- A source checkout holds no libraries, and neither does a build with `-tags htm_noembed`: both need `HTM_LIBRARY_PATH`.

## Options

Leave a field at its zero value for the default. For the `*bool` fields, use `new(true)` or `new(false)`.

| Field | Values | `ModeLLM` default | `ModeFull` default |
|---|---|---|---|
| `Mode` | `ModeLLM`, `ModeFull` | | |
| `URL` | the page's absolute `http(s)` URL | none | none |
| `Charset` | encoding for `ConvertBytes`, such as `"windows-1251"` | detected | detected |
| `HTTPStatus` | the page's HTTP status (100-599) | none | none |
| `Links` | `LinksKeep`, `LinksClean` (no tracking or in-page links), `LinksText` | `LinksClean` | `LinksKeep` |
| `Images` | `ImagesKeep`, `ImagesWithAlt`, `ImagesAlt`, `ImagesDrop` | `ImagesAlt` | `ImagesKeep` |
| `MetadataHeader` | title, description and URL as YAML front matter (`*bool`) | `true` | `false` |
| `MaxTokens` | cut `ModeLLM` output to fit this many tokens (1 or more) | none | none |
| `MaxInputBytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `MaxDepth` | deepest nesting kept, 1 to 1024 | 512 | 512 |
| `Fetch.Refetch` | fetch `URL` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `false` | `false` |
| `Fetch.JSRender` | render JavaScript on every request (`true`) or never (`false`) (`*bool`) | when needed | when needed |
| `Fetch.Location` | fetch from this country, such as `"DE"` | none | none |
| `Fetch.MaxRequests` | most requests per call, 1 to 3 | 3 | 3 |
| `Fetch.APIKey` | the Oxylabs Web API key | `OXYLABS_WEB_API_KEY` | `OXYLABS_WEB_API_KEY` |

The `Fetch` options apply only with `Refetch: true` or in `ConvertURL`, which ignores `Refetch`. `ConvertURL` uses the fetched page's URL and status instead of `URL` and `HTTPStatus`; `Charset` applies to the fetched page.

> **Warning:** On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `MaxInputBytes` with care.

### `Mode`

`ModeLLM` for articles, docs, product pages, listings, forums and tables. `ModeFull` also keeps navigation and footers.

### `Links` and `Images`

On this HTML:

```go
html := `<main><h1>New wing</h1>` +
	`<p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>` +
	`<p><img src="https://example.com/wing.jpg" alt="The new wing"></p>` +
	`<p><img src="https://example.com/map.png"></p>` +
	`<p>Opens on Saturday.</p></main>`

res, err := htm.Convert(html, &htm.Options{
	Mode:   htm.ModeFull,
	Links:  htm.LinksClean,
	Images: htm.ImagesWithAlt,
})
```

```text
LinksKeep       Read the [announcement](https://example.com/news?utm_source=feed&page=2).
LinksClean      Read the [announcement](https://example.com/news?page=2).
LinksText       Read the announcement.

ImagesKeep      ![The new wing](https://example.com/wing.jpg)
                ![](https://example.com/map.png)
ImagesWithAlt   ![The new wing](https://example.com/wing.jpg)
ImagesAlt       The new wing
ImagesDrop      (nothing)
```

### `MetadataHeader`

Adds YAML front matter (on by default in `ModeLLM`):

```go
html := `<title>New wing</title><meta name="description" content="Opens on Saturday.">` +
	`<main><h1>New wing</h1><p>Opens on Saturday.</p></main>`

res, err := htm.Convert(html, &htm.Options{URL: "https://example.com/"})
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

```go
html := `<main><h1>New wing</h1>` +
	`<p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>` +
	`<p>Tickets go on sale in March and cost twelve euros for adults.</p>` +
	`<p>Children under twelve enter free of charge with an adult.</p></main>`

res, err := htm.Convert(html, &htm.Options{MaxTokens: 30, MetadataHeader: new(false)})
fmt.Println(res.Truncated) // true
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

Every function returns a `*htm.Result`:

- `Markdown`, also `res.String()`
- `Mode`: `ModeLLM` or `ModeFull`
- `Metadata`: `Title`, `Description`, `Language`, `CanonicalURL`, `URL` (`""` when absent), `OpenGraph` (`map[string][]string`), `JSONLD` (`[]json.RawMessage`)
- `Signals`: `Verdict`, `Refetch`, `VisibleTextChars`, `Reasons`
- `Warnings`, each with a stable `Code`, a `Message` and a `Count`
- `TokenCount` of the Markdown (an estimate, method `Tokenizer`), and `Truncated`
- `Source`: where the HTML came from: `Kind` (`SourceInput` or `SourceOxylabs`), `FinalURL`, `RequestID`, `Requests`

### Errors

Every error is an `*htm.Error` with a stable `Code`, and matches one of these values with `errors.Is`:

- `ErrInvalidOption`: `invalid_option`
- `ErrInputTooLarge`: `input_too_large`
- `ErrBinaryInput`: `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted. Give files and response bodies to `ConvertBytes`: `Convert` turns invalid UTF-8 into U+FFFD first, so most binary data is no longer recognized there
- When fetching: `ErrFallbackNotConfigured`, `ErrInvalidURL`, `ErrOxylabsAPI`, `ErrOxylabsTimeout`, `ErrNetwork`, `ErrRequestLimitReached`
- `ErrInternal` and `ErrInvalidArgument`: a bug; please report it

`ErrLibrary` (the native library could not be unpacked or loaded) is a plain error, not an `*htm.Error`. For `oxylabs_api_error`, `HTTPStatus` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed).

```go
page, err := htm.ConvertURL("https://sandbox.oxylabs.io/products/1", nil)
if errors.Is(err, htm.ErrFallbackNotConfigured) {
	log.Fatal("set OXYLABS_WEB_API_KEY")
}
if e, ok := errors.AsType[*htm.Error](err); ok {
	log.Fatalf("%s (HTTP %d): %s", e.Code, e.HTTPStatus, e.Message)
}
```

## Blocked and empty pages

`res.Signals` says whether the HTML is the page's content:

- `Verdict`: `VerdictOK`, `VerdictThin`, `VerdictEmpty`, `VerdictJSShell`, `VerdictChallenge` (a verification page), `VerdictAccessDenied`, `VerdictRateLimited` or `VerdictErrorPage`
- `Refetch`: true for `VerdictEmpty`, `VerdictJSShell`, `VerdictChallenge`, `VerdictAccessDenied` and `VerdictRateLimited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> **Tip:** Pass the HTTP status (`HTTPStatus`) when you have it: with 403, a page is `VerdictAccessDenied`, or `VerdictChallenge` if it asks for a check; 429 is `VerdictRateLimited`, 404 `VerdictErrorPage`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `Fetch.APIKey`.

> **Tip:** Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```go
// Refetch if the HTML is not the page's content.
res, err := htm.Convert(html, &htm.Options{
	URL:   "https://sandbox.oxylabs.io/products/1",
	Fetch: htm.Fetch{Refetch: true},
})
// res.Source.Kind is SourceOxylabs when it was fetched, SourceInput otherwise.

// Or fetch a URL directly.
page, err := htm.ConvertURL("https://sandbox.oxylabs.io/products/1", nil)
```

- At most 3 requests per call (`Fetch.MaxRequests`). Error pages (404, 500) are never refetched.
- A failed fetch is a warning in `Convert` and `ConvertBytes` (you get your HTML's conversion) and an error in `ConvertURL`.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass `Fetch.APIKey` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `Fetch.APIKey`, `OXYLABS_BASE_URL` counts only from the environment. More in the [fetching guide](../../docs/fetch.md).

## Concurrency

- Every function can be called from many goroutines at once.
- Each call holds an OS thread until it returns, and a call that may fetch uses one or two more. Thousands at once can run out of threads, which ends a Go program: use a bounded worker pool.
- A call takes no `context.Context`: a started conversion or request cannot be stopped, so a service that needs a hard time limit should convert untrusted pages in a separate process.

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [The module on pkg.go.dev]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
