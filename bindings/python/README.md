<h1 align="center">html-to-markdown-converter for Python</h1>

<p align="center">
  <a href="https://pypi.org/project/html-to-markdown-converter/"><img src="https://img.shields.io/pypi/v/html-to-markdown-converter?label=PyPI&color=007ec6" alt="PyPI"></a>
  <img src="https://img.shields.io/badge/Python-3.10%2B-007ec6" alt="Python 3.10 or later">
  <img src="https://img.shields.io/badge/free--threaded-supported-007ec6" alt="Free-threaded Python supported">
  <img src="https://img.shields.io/badge/types-included-007ec6" alt="Type hints included">
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white" alt="Oxylabs on Discord"></a>
</p>

<h3 align="center">Clean Markdown from web pages in milliseconds.</h3>

<p align="center">For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.</p>

---

- Converts pages in milliseconds, in parallel threads
- Keeps the main content (`llm` mode) or the whole page (`full`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- Typed; supports free-threaded Python
- Includes the `htm` command and MCP server

## Install

```sh
pip install html-to-markdown-converter
# or
uv add html-to-markdown-converter
```

Prebuilt wheels for Linux, macOS and Windows ([platforms](#platforms)).

## Quick start

```python
from html_to_markdown_converter import convert

result = convert(html, url="https://example.com/")
print(result)                     # the Markdown
result.metadata.title             # the title
result.signals.verdict            # "ok", "thin", "challenge", …
result.token_count                # estimated tokens
whole = convert(html, mode="full")   # the whole page
```

- `html` is a `str`, or `bytes` in any encoding.
- `url` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

| Name | What it does |
|---|---|
| `convert(html, **options)` | Converts HTML; with `refetch=True`, fetches a blocked page again |
| `convert_async(html, **options)` | `convert` in a worker thread, for `await` |
| `convert_url(url, **options)` | Fetches a URL through the Oxylabs Web API and converts it |
| `convert_url_async(url, **options)` | `convert_url` in a worker thread, for `await` |
| `Conversion` | The result's type, returned by every function ([fields](#results)) |
| `Metadata`, `Signals`, `Source`, `ResultWarning`, `Reason` | Types of the result's parts |
| `ConversionError` | Base error, with a stable `code` |
| `InvalidOptionError` | A bad option (also a `ValueError`) |
| `InputTooLargeError` | Input over `max_input_bytes` |

## Platforms

| Platform | Wheels | Free-threaded |
|---|---|---|
| Linux, glibc 2.34+ | x86-64, ARM64 | yes |
| Linux, musl (Alpine) | x86-64, ARM64 | no |
| macOS 10.12+ (Intel), 11+ (Apple silicon) | Intel, Apple silicon | yes |
| Windows | x86-64, ARM64 | yes |

One wheel covers Python 3.10+ (3.11+ on Windows ARM64); free-threaded 3.14t+ has its own. Other systems, Linux with an older glibc among them, build from source with Rust.

## Options

Keyword-only; omit one or pass `None` for the default.

| Option | Values | `llm` default | `full` default |
|---|---|---|---|
| `mode` | `"llm"`, `"full"` | | |
| `url` | the page's absolute `http(s)` URL | none | none |
| `charset` | encoding of `bytes` input, such as `"windows-1251"` | detected | detected |
| `http_status` | the page's HTTP status (100-599) | none | none |
| `links` | `"keep"`, `"clean"` (no tracking or in-page links), `"text"` | `"clean"` | `"keep"` |
| `images` | `"keep"`, `"with_alt"`, `"alt"`, `"drop"` | `"alt"` | `"keep"` |
| `metadata_header` | title, description and URL as YAML front matter | `True` | `False` |
| `max_tokens` | cut `llm` output to fit this many tokens (1 or more) | none | none |
| `max_input_bytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `max_depth` | deepest nesting kept, 1 to 1024 | 512 | 512 |
| `refetch` | fetch `url` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `False` | `False` |
| `js_render` | render JavaScript on every request | when needed | when needed |
| `location` | fetch from this country, such as `"DE"` | none | none |
| `max_requests` | most requests per call, 1 to 3 | 3 | 3 |
| `oxylabs_api_key` | the Oxylabs Web API key | `OXYLABS_WEB_API_KEY` | `OXYLABS_WEB_API_KEY` |

The fetch options, from `refetch` down, apply only with `refetch=True` or in `convert_url`. `convert_url` takes none of the options `url`, `charset`, `http_status` and `refetch`: they come from the fetch.

> **Warning:** On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `max_input_bytes` with care.

### `mode`

`llm` for articles, docs, product pages, listings, forums and tables. `full` also keeps navigation and footers.

### `links` and `images`

On this HTML:

```python
from html_to_markdown_converter import convert

html = ('<main><h1>New wing</h1>'
        '<p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>'
        '<p><img src="https://example.com/wing.jpg" alt="The new wing"></p>'
        '<p><img src="https://example.com/map.png"></p>'
        '<p>Opens on Saturday.</p></main>')
result = convert(html, mode="full", links="clean", images="with_alt")
```

```text
links="keep"       Read the [announcement](https://example.com/news?utm_source=feed&page=2).
links="clean"      Read the [announcement](https://example.com/news?page=2).
links="text"       Read the announcement.

images="keep"      ![The new wing](https://example.com/wing.jpg)
                   ![](https://example.com/map.png)
images="with_alt"  ![The new wing](https://example.com/wing.jpg)
images="alt"       The new wing
images="drop"      (nothing)
```

### `metadata_header`

Adds YAML front matter (on by default in `llm` mode):

```python
from html_to_markdown_converter import convert

html = ('<title>New wing</title><meta name="description" content="Opens on Saturday.">'
        '<main><h1>New wing</h1><p>Opens on Saturday.</p></main>')
result = convert(html, url="https://example.com/")
```

```text
---
title: "New wing"
description: "Opens on Saturday."
source: "https://example.com/"
---
```

### `max_tokens`

Cuts after the last whole block that fits (inside the first block if it alone is too long; a list or table that does not fit keeps its first whole items or rows) and sets `truncated`. With a small budget, the front matter (title, description, URL) is left out unless the first block of content fits too:

```python
from html_to_markdown_converter import convert

html = ('<main><h1>New wing</h1>'
        '<p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>'
        '<p>Tickets go on sale in March and cost twelve euros for adults.</p>'
        '<p>Children under twelve enter free of charge with an adult.</p></main>')
result = convert(html, max_tokens=30, metadata_header=False)
result.truncated                  # True
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

`convert` returns a `Conversion`:

- `markdown`, also `str(result)`
- `mode`: `"llm"` or `"full"`
- `metadata`: `title`, `description`, `language`, `canonical_url`, `url`, `open_graph`, `json_ld`
- `signals`: `verdict`, `refetch`, `visible_text_chars`, `reasons`
- `warnings`, each with a stable `code`, a `message` and a `count`
- `token_count` of the Markdown (an estimate, method `tokenizer`), and `truncated`
- `source`: where the HTML came from: `kind` (`"input"` or `"oxylabs"`), `final_url`, `request_id`, `requests`

`result.to_dict()` is the whole result as a `dict` for `json.dumps`: the same JSON in every language ([schema](https://github.com/oxylabs/html-to-markdown-converter/blob/main/schema/result.schema.json)), but for JSON-LD numbers, which Python reads as numbers: `2.50` becomes `2.5`, and an integer longer than `int()` reads (4,300 digits by default) becomes a `float`.

### Errors

Every error is a `ConversionError` with a stable `code` (an unknown keyword, `html` that is neither text nor bytes, or a `convert_url` address that is not a string, is Python's own `TypeError`):

- `InvalidOptionError`: `invalid_option` (also a `ValueError`)
- `InputTooLargeError`: `input_too_large`
- `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted
- When fetching: `fallback_not_configured`, `invalid_url`, `oxylabs_api_error`, `oxylabs_timeout`, `network_error`, `request_limit_reached`

For `oxylabs_api_error`, `error.status` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed); it is `None` for other errors.

## Blocked and empty pages

`result.signals` says whether the HTML is the page's content:

- `verdict`: `ok`, `thin`, `empty`, `js_shell`, `challenge` (a verification page), `access_denied`, `rate_limited` or `error_page`
- `refetch`: true for `empty`, `js_shell`, `challenge`, `access_denied` and `rate_limited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/results.md).

> **Tip:** Pass the HTTP status (`http_status`) when you have it: with 403, a page is `access_denied`, or `challenge` if it asks for a check; 429 is `rate_limited`, 404 `error_page`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `oxylabs_api_key=`.

> **Tip:** Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```python
from html_to_markdown_converter import convert, convert_url

# Refetch if the HTML is not the page's content.
result = convert(html, url="https://sandbox.oxylabs.io/products/1", refetch=True)
result.source.kind                # "oxylabs" when it was fetched, "input" otherwise

# Or fetch a URL directly.
result = convert_url("https://sandbox.oxylabs.io/products/1")
```

- At most 3 requests per call (`max_requests`). Error pages (404, 500) are never refetched.
- A failed fetch is a warning in `convert` (you get your HTML's conversion) and an error in `convert_url`.
- `convert_url_async` runs in a worker thread. Cancelling it does not stop a sent request, which is still billed.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass `oxylabs_api_key=` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `oxylabs_api_key=`, `OXYLABS_BASE_URL` counts only from the environment. More in the [fetching guide](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/fetch.md).

## Threads and async

- `convert` is thread-safe and releases the GIL, so threads convert in parallel.
- `await convert_async(…)` runs it in a worker thread.
- A started conversion cannot be stopped, so a service that needs a hard time limit should convert untrusted pages in a separate process.

## Command line and MCP server

```sh
htm page.html -o page.md                    # convert a file
uvx html-to-markdown-converter mcp          # the MCP server, for AI agents
```

Client setup: [MCP guide](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/mcp.md).

## Links

- [Command line](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/cli.md)
- [MCP server](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/mcp.md)
- [Fetching pages](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/fetch.md)
- [Signals and warnings](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/results.md)
- [Known limitations](https://github.com/oxylabs/html-to-markdown-converter/blob/main/docs/known-limitations.md)
- [How it works](https://github.com/oxylabs/html-to-markdown-converter/blob/main/README.md#how-html-to-markdown-works-with-web-api)
- [The package on PyPI](https://pypi.org/project/html-to-markdown-converter/)
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
