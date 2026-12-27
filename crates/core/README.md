<h1 align="center">html-to-markdown-converter</h1>

<p align="center">
  <a href=""><img src="https://img.shields.io/crates/v/html-to-markdown-converter?label=crates.io&color=007ec6" alt="crates.io"></a>
  <a href=""><img src="https://img.shields.io/docsrs/html-to-markdown-converter?label=docs.rs&color=007ec6" alt="docs.rs"></a>
  <img src="https://img.shields.io/badge/Rust-1.95%2B-007ec6" alt="Rust 1.95 or later">
  <img src="https://img.shields.io/badge/unsafe-forbidden-007ec6" alt="No unsafe code">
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
- Refetches blocked and empty pages via the Oxylabs Web API (feature `fetch`)
- Returns metadata and token counts; cuts to a token budget
- No network, file or environment access in the core; no unsafe code
- Includes the `htm` command and MCP server (feature `cli`)

## Install

```sh
cargo add html-to-markdown-converter
# with fetching:
cargo add html-to-markdown-converter --features fetch
```

Rust 1.95 or later.

## Quick start

```rust
use html_to_markdown_converter::{Mode, Options, convert};

fn main() -> Result<(), html_to_markdown_converter::Error> {
    let html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>";
    let result = convert(html, &Options::new().with_url("https://example.com/"))?;
    println!("{result}");                          // the Markdown
    println!("{:?}", result.metadata().title());   // Some("New wing")
    println!("{:?}", result.signals().verdict());  // Thin
    println!("{:?}", result.token_count());        // estimated tokens
    let whole = convert(html, &Options::new().with_mode(Mode::Full))?; // the whole page
    println!("{whole}");
    Ok(())
}
```

- `convert` takes `&str`; `convert_bytes` takes bytes in any encoding.
- `with_url` is optional: it makes links absolute, and refetching needs it.
- Broken HTML is never an error.

## API

| Name | What it does |
|---|---|
| `convert(html, &options)` | Converts HTML text |
| `convert_bytes(bytes, &options)` | Converts bytes, detecting their encoding |
| `Options`, `Mode`, `Links`, `Images` | The options ([below](#options)) |
| `Conversion` | The result's type, returned by every function ([fields](#results)) |
| `Metadata`, `Signals`, `Verdict`, `Source`, `SourceKind`, `Warning`, `WarningCode`, `Reason` | Types of the result's parts |
| `Error` | `invalid_option`, `input_too_large` or `binary_input`, with a stable `code()` |

With the `fetch` feature ([fetching](#fetching-pages)):

| Name | What it does |
|---|---|
| `fetch::Client` | The Web API client; `Client::from_env()` reads the key |
| `client.convert(html, &options)` | Converts HTML; fetches the page again when the HTML is not its content |
| `client.convert_url(url, &options)` | Fetches a URL through the Oxylabs Web API and converts it |
| `client.fetch_url(url, &options)` | `convert_url`, also returning the fetched HTML |
| `client.with_fetch_options(fetch)` | The client with other `FetchOptions`: JavaScript, the country, the most requests, a time limit |
| `fetch::Error` | Every fetch error, with a stable `code()` |

## Options

`Options::new()` gives the defaults; each `with_…` method sets one option.

| Method | Values | `llm` default | `full` default |
|---|---|---|---|
| `with_mode` | `Mode::Llm`, `Mode::Full` | | |
| `with_url` | the page's absolute `http(s)` URL | none | none |
| `with_charset` | encoding for `convert_bytes`, such as `"windows-1251"` | detected | detected |
| `with_http_status` | the page's HTTP status (100-599) | none | none |
| `with_links` | `Links::Keep`, `Links::Clean` (no tracking or in-page links), `Links::Text` | `Clean` | `Keep` |
| `with_images` | `Images::Keep`, `Images::WithAlt`, `Images::Alt`, `Images::Drop` | `Alt` | `Keep` |
| `with_metadata_header` | title, description and URL as YAML front matter | `true` | `false` |
| `with_max_tokens` | cut `llm` output to fit this many tokens (1 or more) | none | none |
| `with_max_input_bytes` | largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `with_max_depth` | deepest nesting kept, 1 to 1024 | 512 | 512 |

`Options` also deserializes from JSON, with the snake_case names of the [schema](../../schema/options.schema.json). An unknown name or value, or a wrong type, is an error of your JSON library (such as `serde_json::Error`); a value out of range is `invalid_option` when converting.

> [!WARNING]
> On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `with_max_input_bytes` with care.

### `with_mode`

`Mode::Llm` for articles, docs, product pages, listings, forums and tables. `Mode::Full` also keeps navigation and footers.

### `with_links` and `with_images`

On this HTML:

```rust
use html_to_markdown_converter::{Images, Links, Mode, Options, convert};

fn main() -> Result<(), html_to_markdown_converter::Error> {
    let html = concat!(
        "<main><h1>New wing</h1>",
        "<p>Read the <a href=\"https://example.com/news?utm_source=feed&amp;page=2\">announcement</a>.</p>",
        "<p><img src=\"https://example.com/wing.jpg\" alt=\"The new wing\"></p>",
        "<p><img src=\"https://example.com/map.png\"></p>",
        "<p>Opens on Saturday.</p></main>",
    );
    let options = Options::new()
        .with_mode(Mode::Full)
        .with_links(Links::Clean)
        .with_images(Images::WithAlt);
    let result = convert(html, &options)?;
    println!("{result}");
    Ok(())
}
```

```text
Links::Keep       Read the [announcement](https://example.com/news?utm_source=feed&page=2).
Links::Clean      Read the [announcement](https://example.com/news?page=2).
Links::Text       Read the announcement.

Images::Keep      ![The new wing](https://example.com/wing.jpg)
                  ![](https://example.com/map.png)
Images::WithAlt   ![The new wing](https://example.com/wing.jpg)
Images::Alt       The new wing
Images::Drop      (nothing)
```

### `with_metadata_header`

Adds YAML front matter (on by default in `llm` mode):

```rust
use html_to_markdown_converter::{Options, convert};

fn main() -> Result<(), html_to_markdown_converter::Error> {
    let html = concat!(
        "<title>New wing</title><meta name=\"description\" content=\"Opens on Saturday.\">",
        "<main><h1>New wing</h1><p>Opens on Saturday.</p></main>",
    );
    let result = convert(html, &Options::new().with_url("https://example.com/"))?;
    println!("{result}");
    Ok(())
}
```

```text
---
title: "New wing"
description: "Opens on Saturday."
source: "https://example.com/"
---
```

### `with_max_tokens`

Cuts after the last whole block that fits (inside the first block if it alone is too long; a list or table that does not fit keeps its first whole items or rows) and sets `truncated()`. With a small budget, the front matter (title, description, URL) is left out unless the first block of content fits too:

```rust
use html_to_markdown_converter::{Options, convert};

fn main() -> Result<(), html_to_markdown_converter::Error> {
    let html = concat!(
        "<main><h1>New wing</h1>",
        "<p>The museum opens its new wing on Saturday, with three galleries of early photographs.</p>",
        "<p>Tickets go on sale in March and cost twelve euros for adults.</p>",
        "<p>Children under twelve enter free of charge with an adult.</p></main>",
    );
    let result = convert(html, &Options::new().with_max_tokens(30).with_metadata_header(false))?;
    println!("{}", result.truncated());           // true
    Ok(())
}
```

```text
# New wing

The museum opens its new wing on Saturday, with three galleries of early photographs.
```

## Results

`convert` returns a `Conversion`:

- `markdown()`, also its `Display` form
- `mode()`: `Mode::Llm` or `Mode::Full`
- `metadata()`: `title()`, `description()`, `language()`, `canonical_url()`, `url()`, `open_graph()`, `json_ld()`
- `signals()`: `verdict()`, `refetch()`, `visible_text_chars()`, `reasons()`
- `warnings()`, each with a stable `code()`, a `message()` and a `count()`
- `token_count()` of the Markdown (an estimate, method `tokenizer()`; an `Option`, `Some` for every result of a conversion), and `truncated()`
- `source()`: where the HTML came from: `kind()` (`Input` or `Oxylabs`), `final_url()`, `request_id()`, `requests()`

It serializes to the same JSON as every language ([schema](../../schema/result.schema.json)), for example with `serde_json::to_string(&result)` (add `serde_json` to your dependencies).

### Errors

Every error has a stable `code()`:

- `Error`: `invalid_option`, `input_too_large`, or `binary_input` for binary data, such as a page saved still compressed, an image or a PDF, of which nothing is converted
- `fetch::Error`, when fetching: also `fallback_not_configured`, `invalid_url`, `oxylabs_api_error`, `oxylabs_timeout`, `network_error`, `request_limit_reached`; for `oxylabs_api_error`, `status()` is the HTTP status the Web API answered with (401, 429, 5xx)

## Blocked and empty pages

`result.signals()` says whether the HTML is the page's content:

- `verdict()`: `Ok`, `Thin`, `Empty`, `JsShell`, `Challenge` (a verification page), `AccessDenied`, `RateLimited` or `ErrorPage`; `as_str()` gives its JSON name, such as `js_shell`
- `refetch()`: true for `Empty`, `JsShell`, `Challenge`, `AccessDenied` and `RateLimited`: the pages that fetching again can fix

The Markdown is returned either way. All verdicts and warnings: [docs/results.md](../../docs/results.md).

> [!TIP]
> Pass the HTTP status (`with_http_status`) when you have it: with 403, a page is `AccessDenied`, or `Challenge` if it asks for a check; 429 is `RateLimited`, 404 `ErrorPage`.

## Fetching pages

The `fetch` feature uses the Oxylabs Web API; each request costs credit. The key comes from `OXYLABS_WEB_API_KEY`, or from `Client::builder` in code.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```rust,ignore
use html_to_markdown_converter::Options;
use html_to_markdown_converter::fetch::{Client, FetchOptions, JsRender};

let client = Client::from_env()?;   // the key from OXYLABS_WEB_API_KEY

// Refetch if the HTML is not the page's content.
let options = Options::new().with_url("https://sandbox.oxylabs.io/products/1");
let result = client.convert(html, &options)?;
result.source().kind();           // SourceKind::Oxylabs when it was fetched, Input otherwise

// Or fetch a URL directly.
let page = client.convert_url("https://sandbox.oxylabs.io/products/1", &Options::new())?;

// Other fetch options: a cheap copy of the client.
let rendered = client.with_fetch_options(FetchOptions::new().with_js_render(JsRender::Always));
```

- At most 3 requests per call (`FetchOptions::with_max_requests`). Error pages (404, 500) are never refetched.
- A failed fetch is a warning in `convert` (you get your HTML's conversion) and an error in `convert_url`.
- `client.refetch(conversion, &options)` refetches a conversion you already made.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key, unless you pass one to `Client::builder` | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | Time limit per request, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | Request cap per process, such as `100/1h` | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. Oxylabs still fetches the page itself | none |

`Client::from_env` reads them from the environment, and the key and `OXYLABS_BASE_URL` also from the nearest `.env` file. `Client::builder` takes the key and these settings in code instead. It still reads the proxy variables, because the proxy belongs to the network the program runs on:

```rust,ignore
use html_to_markdown_converter::fetch::{ApiKey, Client};

let client = Client::builder(ApiKey::new(key)?)
    .base_url("https://webapi.oxylabs.io")   // the default; OXYLABS_BASE_URL is not read
    .timeout(std::time::Duration::from_secs(60))
    .build()?;
```

More in the [fetching guide](../../docs/fetch.md).

### Logging

The `fetch` feature caps the `log` crate at debug level for the whole program (through `log`'s `max_level_debug` and `release_max_level_debug` features), so `trace` records of every crate are left out. At `trace` level the HTTP library logs the bytes it sends, which include the key; with the cap, the key never reaches a log.

## Threads

- `convert` is thread-safe: the public types are `Send` and `Sync`, so threads convert in parallel.
- The fetch methods block while they wait for the Web API; in async code, call them from a blocking task.

## Command line and MCP server

```sh
cargo install html-to-markdown-converter --features cli
htm page.html -o page.md                    # convert a file
htm mcp                                     # the MCP server, for AI agents
```

Client setup: [MCP guide](../../docs/mcp.md).

## Links

- [Command line](../../docs/cli.md)
- [MCP server](../../docs/mcp.md)
- [Fetching pages](../../docs/fetch.md)
- [Signals and warnings](../../docs/results.md)
- [Known limitations](../../docs/known-limitations.md)
- [How it works](../../README.md#how-html-to-markdown-works-with-web-api)
- [API documentation]()
- [The crate on crates.io]()
- [Oxylabs on Discord](https://discord.gg/Pds3gBmKMH)

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
