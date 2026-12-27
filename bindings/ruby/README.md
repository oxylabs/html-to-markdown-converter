<h1 align="center">html-to-markdown-converter for Ruby</h1>

<p align="center">
  <a href=""><img src="https://img.shields.io/gem/v/html-to-markdown-converter?label=RubyGems&color=007ec6" alt="RubyGems"></a>
  <img src="https://img.shields.io/badge/Ruby-3.3%2B-007ec6" alt="Ruby 3.3 or later">
  <img src="https://img.shields.io/badge/RBS%20types-included-007ec6" alt="RBS types included">
  <img src="https://img.shields.io/badge/gem%20dependencies-none-007ec6" alt="No gem dependencies">
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white" alt="Oxylabs on Discord"></a>
</p>

<h3 align="center">Clean Markdown from web pages in milliseconds.</h3>

<p align="center">For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.</p>

---

- Converts pages in milliseconds, in parallel threads
- Keeps the main content (`:llm` mode) or the whole page (`:full`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- RBS types; no gem dependencies

## Install

```sh
gem install html-to-markdown-converter
```

Ruby 3.3 or later. RubyGems picks the gem for your system, with the native library in it ([platforms](#platforms)).

With Bundler on Ruby 4.0 or later, also add Fiddle, which the gem loads the library with: it comes with Ruby, but Bundler loads it only when the Gemfile lists it.

```ruby
gem "html-to-markdown-converter"
gem "fiddle" # Ruby 4.0 or later
```

Bundler may then build a newer Fiddle from source, which needs a C compiler and the libffi headers (`build-essential libffi-dev` on Debian and Ubuntu, `build-base libffi-dev` on Alpine).

## Quick start

```ruby
require "html_to_markdown_converter"

html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>"

result = HtmlToMarkdownConverter.convert(html, url: "https://example.com/")
puts result                       # the Markdown
result.metadata.title             # the title
result.signals.verdict            # :ok, :thin, :challenge, …
result.token_count                # estimated tokens
whole = HtmlToMarkdownConverter.convert(html, mode: :full)   # the whole page
```

- `convert` takes text (invalid sequences become U+FFFD); `convert_bytes` takes bytes in any encoding. Give it what `File.binread` or a response returns: `convert` may not recognize binary data.
- `url:` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

All in the module `HtmlToMarkdownConverter`:

| Name | What it does |
|---|---|
| `convert(html, **options)` | Converts HTML text; with `refetch: true`, fetches a blocked page again |
| `convert_bytes(html, **options)` | Converts bytes, detecting their encoding |
| `convert_url(url, **options)` | Fetches a URL through the Oxylabs Web API and converts it |
| `Result` | The result's type, returned by every method ([fields](#results)) |
| `Error` | Base error, with a stable `code` ([classes](#errors)) |
| `LibraryError` | The native library could not be loaded |

## Platforms

| Platform | Gem platforms |
|---|---|
| Linux, glibc 2.34+ | `x86_64-linux-gnu`, `aarch64-linux-gnu` |
| Linux, musl (Alpine) | `x86_64-linux-musl`, `aarch64-linux-musl` |
| macOS | `x86_64-darwin`, `arm64-darwin` |
| Windows | `x64-mingw-ucrt`, `aarch64-mingw-ucrt` |

On Windows, the native library needs Microsoft's Visual C++ Redistributable, which most systems already have ([download](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)).

On other systems, RubyGems installs a gem without a library. `HTM_LIBRARY_PATH`, an absolute path, names the `libhtm.so`, `libhtm.dylib` or `htm.dll` to load there, or instead of a gem's own.

## Options

Keyword arguments; leave one out for the default. `mode:`, `links:` and `images:` take a Symbol or a String.

| Option | Values | `:llm` default | `:full` default |
|---|---|---|---|
| `mode:` | `:llm`, `:full` | | |
| `url:` | the page's absolute `http(s)` URL | none | none |
| `charset:` | encoding for `convert_bytes`, such as `"windows-1251"` | detected | detected |
| `http_status:` | the page's HTTP status (100-599) | none | none |
| `links:` | `:keep`, `:clean` (no tracking or in-page links), `:text` | `:clean` | `:keep` |
| `images:` | `:keep`, `:with_alt`, `:alt`, `:drop` | `:alt` | `:keep` |
| `metadata_header:` | title, description and URL as YAML front matter | `true` | `false` |
| `max_tokens:` | cut `:llm` output to fit this many tokens (1 or more) | none | none |
| `max_input_bytes:` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `max_depth:` | deepest nesting kept, 1 to 1024 | 512 | 512 |
| `refetch:` | fetch `url:` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `false` | `false` |
| `js_render:` | render JavaScript on every request (`true`) or never (`false`) | when needed | when needed |
| `location:` | fetch from this country, such as `"DE"` | none | none |
| `max_requests:` | most requests per call, 1 to 3 | 3 | 3 |
| `api_key:` | the Oxylabs Web API key | `OXYLABS_WEB_API_KEY` | `OXYLABS_WEB_API_KEY` |

The fetch options, from `refetch:` down, apply only with `refetch: true` or in `convert_url`. `convert_url` takes none of the options `url:`, `charset:`, `http_status:` and `refetch:`: they come from the fetch.

> [!WARNING]
> On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `max_input_bytes:` with care.

### `mode:`

`:llm` for articles, docs, product pages, listings, forums and tables. `:full` also keeps navigation and footers.

### `links:` and `images:`

On this HTML:

```ruby
html = <<~HTML
  <main><h1>New wing</h1>
  <p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>
  <p><img src="https://example.com/wing.jpg" alt="The new wing"></p>
  <p><img src="https://example.com/map.png"></p>
  <p>Opens on Saturday.</p></main>
HTML
result = HtmlToMarkdownConverter.convert(html, mode: :full, links: :clean, images: :with_alt)
```

```text
links: :keep        Read the [announcement](https://example.com/news?utm_source=feed&page=2).
links: :clean       Read the [announcement](https://example.com/news?page=2).
links: :text        Read the announcement.

images: :keep       ![The new wing](https://example.com/wing.jpg)
                    ![](https://example.com/map.png)
images: :with_alt   ![The new wing](https://example.com/wing.jpg)
images: :alt        The new wing
images: :drop       (nothing)
```

### `metadata_header:`

Adds YAML front matter (on by default in `:llm` mode):

```ruby
html = <<~HTML
  <title>New wing</title><meta name="description" content="Opens on Saturday.">
  <main><h1>New wing</h1><p>Opens on Saturday.</p></main>
HTML
result = HtmlToMarkdownConverter.convert(html, url: "https://example.com/")
```

```text
---
title: "New wing"
description: "Opens on Saturday."
source: "https://example.com/"
---
```

### `max_tokens:`

Cuts after the last whole block that fits (inside the first block if it alone is too long; a list or table that does not fit keeps its first whole items or rows) and sets `truncated?`. With a small budget, the front matter (title, description, URL) is left out unless the first block of content fits too:

```ruby
html = <<~HTML
  <main><h1>New wing</h1>
  <p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>
  <p>Tickets go on sale in March and cost twelve euros for adults.</p>
  <p>Children under twelve enter free of charge with an adult.</p></main>
HTML
result = HtmlToMarkdownConverter.convert(html, max_tokens: 30, metadata_header: false)
result.truncated?                 # => true
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

Every method returns a `Result`, a frozen `Data` object:

- `markdown`, also `result.to_s`
- `mode`: `:llm` or `:full`
- `metadata`: `title`, `description`, `language`, `canonical_url`, `url`, `open_graph`, `json_ld` (each block as JSON text)
- `signals`: `verdict`, `refetch?`, `visible_text_chars`, `reasons`
- `warnings`, each with a stable `code`, a `message` and a `count`
- `token_count` of the Markdown (an estimate, method `tokenizer`), and `truncated?`
- `source`: where the HTML came from: `kind` (`:input` or `:oxylabs`), `final_url`, `request_id`, `requests`
- `schema_version`: the version of the result's shape

`result.to_h` is the whole result as Hashes and Arrays. `result.to_json` is it as JSON, the same in every language ([schema](../../schema/result.schema.json)); the result keeps the native library's copy of itself for this until the garbage collector frees it.

### Errors

Every error is an `HtmlToMarkdownConverter::Error` (a `StandardError`) with a stable `code`:

- `InvalidOptionError`: `invalid_option`
- `InputTooLargeError`: `input_too_large`
- `BinaryInputError`: `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted
- When fetching: `FallbackNotConfiguredError`, `InvalidUrlError`, `OxylabsApiError`, `OxylabsTimeoutError`, `NetworkError`, `RequestLimitReachedError`
- `InternalError` and `InvalidArgumentError`: a bug; please report it

For `OxylabsApiError`, `http_status` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed). An unknown keyword is Ruby's own `ArgumentError`, and HTML or a URL that is not a String a `TypeError`. `require` raises `LibraryError` (not an `Error`) when the native library cannot be loaded, and Ruby's `LoadError` without Fiddle.

```ruby
begin
  HtmlToMarkdownConverter.convert(html, max_input_bytes: 1024)
rescue HtmlToMarkdownConverter::InputTooLargeError => e
  warn "#{e.code}: #{e.message}"
end
```

## Blocked and empty pages

`result.signals` says whether the HTML is the page's content:

- `verdict`: `:ok`, `:thin`, `:empty`, `:js_shell`, `:challenge` (a verification page), `:access_denied`, `:rate_limited` or `:error_page`
- `refetch?`: true for `:empty`, `:js_shell`, `:challenge`, `:access_denied` and `:rate_limited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> [!TIP]
> Pass the HTTP status (`http_status:`) when you have it: with 403, a page is `:access_denied`, or `:challenge` if it asks for a check; 429 is `:rate_limited`, 404 `:error_page`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `api_key:`.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```ruby
# Refetch if the HTML is not the page's content.
result = HtmlToMarkdownConverter.convert(html, url: "https://sandbox.oxylabs.io/products/1", refetch: true)
result.source.kind                # :oxylabs when it was fetched, :input otherwise

# Or fetch a URL directly.
page = HtmlToMarkdownConverter.convert_url("https://sandbox.oxylabs.io/products/1")
```

- At most 3 requests per call (`max_requests:`). Error pages (404, 500) are never refetched.
- A failed fetch is a warning in `convert` and `convert_bytes` (you get your HTML's conversion) and an error in `convert_url`.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass `api_key:` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `api_key:`, `OXYLABS_BASE_URL` counts only from the environment. More in the [fetching guide](../../docs/fetch.md).

## Threads

- Every method is thread-safe and runs without Ruby's global VM lock, so threads convert in parallel.
- A started conversion cannot be stopped: `Timeout.timeout` and `Thread#raise` take effect after it returns. A service that needs a hard time limit should convert untrusted pages in a separate process.
- Ractors other than the main one are not supported.

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [The gem on RubyGems]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
