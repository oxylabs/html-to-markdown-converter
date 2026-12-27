<h1 align="center">html-to-markdown-converter for Node.js</h1>

<p align="center">
  <a href=""><img src="https://img.shields.io/npm/v/html-to-markdown-converter?label=npm&color=007ec6" alt="npm"></a>
  <img src="https://img.shields.io/badge/Node.js-22%2B-007ec6" alt="Node.js 22 or later">
  <img src="https://img.shields.io/badge/TypeScript-included-007ec6" alt="TypeScript declarations included">
  <img src="https://img.shields.io/badge/install%20scripts-none-007ec6" alt="No install scripts">
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/Discord-Oxylabs-007ec6?logo=discord&logoColor=white" alt="Oxylabs on Discord"></a>
</p>

<h3 align="center">Clean Markdown from web pages in milliseconds.</h3>

<p align="center">For AI workflows, web scrapers and any HTML-to-Markdown pipeline. Strips menus, ads and other boilerplate, detects blocked pages, and refetches them on request.</p>

---

- Converts pages in milliseconds, in native code
- Keeps the main content (`llm` mode) or the whole page (`full`)
- Handles complex tables, nested structures and merged cells
- Detects CAPTCHAs, blocked, rate-limited, error and empty pages
- Refetches blocked and empty pages via the Oxylabs Web API (optional)
- Returns metadata and token counts; cuts to a token budget
- TypeScript types; ES modules and CommonJS
- Includes the `htm` command and MCP server

## Install

```sh
npm install html-to-markdown-converter
# or
pnpm add html-to-markdown-converter
# or
yarn add html-to-markdown-converter
# or
bun add html-to-markdown-converter
```

Prebuilt for Linux, macOS and Windows ([platforms](#platforms)), with no install scripts.

## Quick start

```js
import { convert } from 'html-to-markdown-converter'   // or require('html-to-markdown-converter')

const result = convert(html, { url: 'https://example.com/' })
console.log(String(result))       // the Markdown
result.metadata.title             // the title
result.signals.verdict            // 'ok', 'thin', 'challenge', …
result.tokenCount                 // estimated tokens
const whole = convert(html, { mode: 'full' })   // the whole page
```

- `html` is a string, or a `Uint8Array` (a `Buffer`, say) in any encoding.
- `url` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

| Name | What it does |
|---|---|
| `convert(html, options?)` | Converts HTML on the calling thread |
| `convertAsync(html, options?)` | Converts off the event loop; with `refetch: true`, fetches a blocked page again |
| `convertUrl(url, options?)` | Fetches a URL through the Oxylabs Web API and converts it |
| `Conversion` | The result's type, returned by every function ([fields](#results)) |
| `Options`, `FetchOptions`, `UrlOptions` | TypeScript types of the options |
| `Metadata`, `Signals`, `Source`, `Warning`, `Reason` | TypeScript types of the result's parts |
| `ConversionError` | Base error, with a stable `code` |
| `InvalidOptionError` | A bad option |
| `InputTooLargeError` | Input over `maxInputBytes` |

## Platforms

| Platform | Packages |
|---|---|
| Linux, glibc 2.34+ | x86-64, ARM64 |
| Linux, musl (Alpine) | x86-64, ARM64 |
| macOS | Intel, Apple silicon |
| Windows | x86-64, ARM64 |

Node.js 22+. Only your system's native package is installed. On Windows, the addon needs Microsoft's Visual C++ Redistributable, which most systems already have ([download](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)).

> [!NOTE]
> An error that the native package "is not installed" means it was skipped (`--omit=optional`) or `node_modules` came from another machine. Reinstall.

## Options

Omit an option, or pass `undefined` or `null`, for the default. Unknown names are errors.

| Option | Values | `llm` default | `full` default |
|---|---|---|---|
| `mode` | `'llm'`, `'full'` | | |
| `url` | the page's absolute `http(s)` URL | none | none |
| `charset` | encoding of `Uint8Array` input, such as `'windows-1251'` | detected | detected |
| `httpStatus` | the page's HTTP status (100-599) | none | none |
| `links` | `'keep'`, `'clean'` (no tracking or in-page links), `'text'` | `'clean'` | `'keep'` |
| `images` | `'keep'`, `'with_alt'`, `'alt'`, `'drop'` | `'alt'` | `'keep'` |
| `metadataHeader` | title, description and URL as YAML front matter | `true` | `false` |
| `maxTokens` | cut `llm` output to fit this many tokens (1 or more) | none | none |
| `maxInputBytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `maxDepth` | deepest nesting kept, 1 to 1024 | 512 | 512 |
| `refetch` | fetch `url` again when the HTML is not the page's content ([fetching](#fetching-pages)) | `false` | `false` |
| `jsRender` | render JavaScript on every request | when needed | when needed |
| `location` | fetch from this country, such as `'DE'` | none | none |
| `maxRequests` | most requests per call, 1 to 3 | 3 | 3 |
| `oxylabsApiKey` | the Oxylabs Web API key | `OXYLABS_WEB_API_KEY` | `OXYLABS_WEB_API_KEY` |

The fetch options, from `refetch` down, work in `convertAsync` (`convertUrl` takes them all but `refetch`); `convert` refuses them. `convertUrl` takes none of the options `url`, `charset` and `httpStatus`: they come from the fetch.

> [!WARNING]
> On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `maxInputBytes` with care.

### `mode`

`llm` for articles, docs, product pages, listings, forums and tables. `full` also keeps navigation and footers.

### `links` and `images`

On this HTML:

```js
import { convert } from 'html-to-markdown-converter'

const html = '<main><h1>New wing</h1>' +
  '<p>Read the <a href="https://example.com/news?utm_source=feed&amp;page=2">announcement</a>.</p>' +
  '<p><img src="https://example.com/wing.jpg" alt="The new wing"></p>' +
  '<p><img src="https://example.com/map.png"></p>' +
  '<p>Opens on Saturday.</p></main>'
const result = convert(html, { mode: 'full', links: 'clean', images: 'with_alt' })
```

```text
links: 'keep'       Read the [announcement](https://example.com/news?utm_source=feed&page=2).
links: 'clean'      Read the [announcement](https://example.com/news?page=2).
links: 'text'       Read the announcement.

images: 'keep'      ![The new wing](https://example.com/wing.jpg)
                    ![](https://example.com/map.png)
images: 'with_alt'  ![The new wing](https://example.com/wing.jpg)
images: 'alt'       The new wing
images: 'drop'      (nothing)
```

### `metadataHeader`

Adds YAML front matter (on by default in `llm` mode):

```js
import { convert } from 'html-to-markdown-converter'

const html = '<title>New wing</title><meta name="description" content="Opens on Saturday.">' +
  '<main><h1>New wing</h1><p>Opens on Saturday.</p></main>'
const result = convert(html, { url: 'https://example.com/' })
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

```js
import { convert } from 'html-to-markdown-converter'

const html = '<main><h1>New wing</h1>' +
  '<p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>' +
  '<p>Tickets go on sale in March and cost twelve euros for adults.</p>' +
  '<p>Children under twelve enter free of charge with an adult.</p></main>'
const result = convert(html, { maxTokens: 30, metadataHeader: false })
result.truncated                  // true
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

`convert` returns a `Conversion`:

- `markdown`, also `String(result)`
- `mode`: `'llm'` or `'full'`
- `metadata`: `title`, `description`, `language`, `canonicalUrl`, `url`, `openGraph`, `jsonLd`
- `signals`: `verdict`, `refetch`, `visibleTextChars`, `reasons`
- `warnings`, each with a stable `code`, a `message` and a `count`
- `tokenCount` of the Markdown (an estimate, method `tokenizer`), and `truncated`
- `source`: where the HTML came from: `kind` (`'input'` or `'oxylabs'`), `finalUrl`, `requestId`, `requests`

`JSON.stringify(result)` is the whole result as JSON, the same in every language. Its keys are snake_case (`token_count`), as in the [schema](../../schema/result.schema.json); the properties above are camelCase (`tokenCount`). JSON-LD numbers are JavaScript numbers: `2.50` becomes `2.5`, and whole numbers above 2^53 are rounded.

### Errors

Every error is a `ConversionError` with a stable `code` (a wrong type of `html`, `options` or `url` is Node's own `TypeError`, code `ERR_INVALID_ARG_TYPE`); async functions reject:

- `InvalidOptionError`: `invalid_option`
- `InputTooLargeError`: `input_too_large`
- `binary_input`: the input is binary data, not HTML, such as a page saved still compressed, an image or a PDF; nothing is converted
- When fetching: `fallback_not_configured`, `invalid_url`, `oxylabs_api_error`, `oxylabs_timeout`, `network_error`, `request_limit_reached`

For `oxylabs_api_error`, `error.status` is the HTTP status the Web API answered with (401 for a rejected key, 429 for too many requests, 5xx when it failed); other errors have none.

```js
import { convert, InputTooLargeError } from 'html-to-markdown-converter'

try {
  convert(html, { maxInputBytes: 1024 })
} catch (error) {
  if (error instanceof InputTooLargeError) { /* … */ }
}
```

## Blocked and empty pages

`result.signals` says whether the HTML is the page's content:

- `verdict`: `ok`, `thin`, `empty`, `js_shell`, `challenge` (a verification page), `access_denied`, `rate_limited` or `error_page`
- `refetch`: true for `empty`, `js_shell`, `challenge`, `access_denied` and `rate_limited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> [!TIP]
> Pass the HTTP status (`httpStatus`) when you have it: with 403, a page is `access_denied`, or `challenge` if it asks for a check; 429 is `rate_limited`, 404 `error_page`.

## Fetching pages

Fetching uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY` or `oxylabsApiKey`.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```js
import { convertAsync, convertUrl } from 'html-to-markdown-converter'

// Refetch if the HTML is not the page's content.
const result = await convertAsync(html, { url: 'https://sandbox.oxylabs.io/products/1', refetch: true })
result.source.kind                // 'oxylabs' when it was fetched, 'input' otherwise

// Or fetch a URL directly.
const page = await convertUrl('https://sandbox.oxylabs.io/products/1')
```

- At most 3 requests per call (`maxRequests`). Error pages (404, 500) are never refetched.
- Unlike Python's `convert`, this one never fetches: a request would block the event loop for seconds, so fetching is in `convertAsync`.
- A failed fetch is a warning in `convertAsync` and a rejection in `convertUrl`.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass `oxylabsApiKey` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

Read from the environment. The key and `OXYLABS_BASE_URL` can also come from the nearest `.env` file; with `oxylabsApiKey`, `OXYLABS_BASE_URL` counts only from the environment. More in the [fetching guide](../../docs/fetch.md).

## Async

- `convert` blocks the event loop while it converts: a few milliseconds for most pages, longer for very large ones.
- `convertAsync` and `convertUrl` run on the libuv thread pool (raise `UV_THREADPOOL_SIZE` for more than 4).
- Calls cannot be cancelled. Your own timeout stops the wait, not a sent request, which is still billed.
- A started conversion cannot be stopped, so a service that needs a hard time limit should convert untrusted pages in a separate process.

## Command line and MCP server

```sh
npx html-to-markdown-converter page.html -o page.md   # convert a file
npx -y html-to-markdown-converter mcp                 # the MCP server, for AI agents
```

Client setup: [MCP guide](../../docs/mcp.md).

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [The package on npm]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
