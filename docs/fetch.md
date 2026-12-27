# Fetching pages

The converter can fetch a page through the [Oxylabs Web API](https://oxylabs.io/products/web-api) and convert it. Fetching is optional: without a key, nothing is fetched and everything else works the same. Each request uses Web API credit.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

There are two ways to fetch:

- **Convert a URL.** The page is always fetched.
- **Refetch.** You convert HTML you already have, with its `url`, and turn refetching on. The page is fetched only when its HTML is not its content: an empty page, an app shell, or a verification, access-denied or rate-limit page.

The key comes from `OXYLABS_WEB_API_KEY`, in the environment or in a `.env` file in the current directory or the nearest parent directory that has one. The language packages also take it as an argument; a key given that way is sent to `OXYLABS_BASE_URL` only when that is set in the environment, never from a `.env` file. There is no command-line flag for it.

## Python

```python
from html_to_markdown_converter import convert, convert_url

html = open("page.html", encoding="utf-8").read()
page = convert_url("https://sandbox.oxylabs.io/products/1")
result = convert(html, url="https://sandbox.oxylabs.io/products/1", refetch=True)
result.source.kind                # "oxylabs" when it was fetched, "input" otherwise
```

## Node.js

```js
import { readFileSync } from 'node:fs'
import { convertAsync, convertUrl } from 'html-to-markdown-converter'

const html = readFileSync('page.html', 'utf8')
const page = await convertUrl('https://sandbox.oxylabs.io/products/1')
const result = await convertAsync(html, { url: 'https://sandbox.oxylabs.io/products/1', refetch: true })
result.source.kind                // 'oxylabs' when it was fetched, 'input' otherwise
```

## Rust

```sh
cargo add html-to-markdown-converter --features fetch
```

```rust,no_run
use html_to_markdown_converter::Options;
use html_to_markdown_converter::fetch::{Client, Error, FetchOptions, JsRender};

fn main() -> Result<(), Error> {
    // An error (fallback_not_configured) when no key is set.
    let client = Client::from_env()?;

    let page = client.convert_url("https://sandbox.oxylabs.io/products/1", &Options::new())?;
    println!("{page}");

    // Fetched again only when the HTML is not the page's content.
    let options = Options::new().with_url("https://sandbox.oxylabs.io/products/1");
    let result = client.convert("<title>Access denied</title>", &options)?;
    println!("{result}");

    // JavaScript, the country, the most requests and a time limit, when needed.
    let german = client.with_fetch_options(FetchOptions::new().with_location("DE").with_js_render(JsRender::Always));
    let page = german.convert_url("https://sandbox.oxylabs.io/products/1", &Options::new())?;
    println!("{page}");
    Ok(())
}
```

`Client::builder` sets the key and the settings below in code instead of from the environment. It still reads the proxy variables, because the proxy belongs to the network the program runs on:

```rust,no_run
use std::time::Duration;
use html_to_markdown_converter::fetch::{ApiKey, Client, Error};

fn main() -> Result<(), Error> {
    let client = Client::builder(ApiKey::new("your-key")?)
        .base_url("http://localhost:8080")   // instead of OXYLABS_BASE_URL
        .timeout(Duration::from_secs(60))     // instead of HTM_OXYLABS_TIMEOUT_SECS
        .build()?;
    println!("{}", client.base_url());
    Ok(())
}
```

## Command line

```sh
htm https://sandbox.oxylabs.io/products/1                                          # convert a URL
htm page.html --url https://sandbox.oxylabs.io/products/1 --refetch                # refetch if needed
```

The MCP server fetches when a tool is given a `url`: see the [MCP guide](mcp.md).

## How a page is fetched

- A call makes at most 3 requests (`max_requests`, 1 to 3), repeats of failed requests included.
- The first request is plain, or renders JavaScript when the given HTML is an app shell. While the page stays empty or an app shell, the next request renders JavaScript and the last fetches from the country of the page's domain. A short page has its content and is not fetched again.
- `js_render` renders JavaScript on every request, and `location` (such as `DE`) fetches from that country.
- A fetched page is judged with the HTTP status its server answered with, as the Web API reports it. Error pages (404, 500) are never fetched again.
- When refetching, a failed fetch is a `fallback_failed` warning and you get the conversion of your HTML. When converting a URL, it is an error.
- A fetched result's `source` is `oxylabs`, with the request id. When refetching is on and the page was not fetched, a warning says why: `fallback_not_configured` (no key), `fallback_no_url` or `fallback_failed`. Without refetching, Python's and Node.js's `convert` return the conversion alone.

## Settings

These apply to every package, the `htm` command and the MCP server.

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The key; without it nothing is fetched | none |
| `OXYLABS_BASE_URL` | The Web API's address. For testing only: point it to a server you run yourself on this computer that mimics the Oxylabs Web API, so no credit is spent and no real page is fetched. Read from the same place as the key: the `.env` file or the environment; with a key given in code, only the environment. Rust's `Client::new` and `Client::builder` read none of these settings but the proxy: the builder sets them in code | `https://webapi.oxylabs.io` |
| `HTM_OXYLABS_TIMEOUT_SECS` | How long one request may take, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | The most requests per time for the process, such as `100/1h` (units `s`, `m`, `h`) | none |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY` | Proxy for the connection to the Web API, for a network without direct internet access (such as a company network): the first one set; `NO_PROXY` hosts skip it. An `http` or `https` proxy (SOCKS is not supported). A value without a scheme is taken as a host (`proxy:8080` is `http://proxy:8080`); one that cannot be read as an `http` or `https` proxy URL is an error. Oxylabs still fetches the page itself | none |

Only `OXYLABS_WEB_API_KEY` and `OXYLABS_BASE_URL` are read from a `.env` file; the others come only from the environment. [`.env.example`](../.env.example) lists every setting, the MCP server's included.

A value that cannot be used is an `invalid_option` error that names the variable, or the `.env` file it came from.

> [!WARNING]
> On a shared machine, keep the key in the environment rather than in a `.env` file. The search for a `.env` file goes up through parent directories, so another account's `.env` in a shared parent could set the key and the address.

## Errors

Every error has a stable code: `invalid_option`, `invalid_url` (no request was made), `oxylabs_api_error` (with the API's status, also as a `status` field in every language, and problem details), `oxylabs_timeout`, `network_error`, `fallback_not_configured`, `request_limit_reached`, and the conversion's `input_too_large` and `binary_input` (the page is binary data, such as a PDF or an image).

- A URL is checked before any request: local and private addresses and URLs with a user name or password are refused. A message never shows a URL's user name or password, nor those of a mistyped URL read as a file's name (`https//user:pw@host/`, `user:pw@host/`): they are left out, or replaced by `***` with anything else that may be part of the password.
- Answers 429 and 5xx are repeated with a growing pause, within the request limit and the call's time limit.
- A timed-out request is never repeated, because Oxylabs may still have processed it. A connection that could not be made sent nothing, and is repeated. Making one, TLS and a proxy included, may take 10 seconds, or three quarters of a shorter time limit.

## The key

The key is sent only in the `Authorization` header and is never printed: not in errors, debug output or logs. An error answer that echoes it, as sent, escaped in JSON or percent-encoded, shows `***` instead. With fetching turned on, the program's logging is capped below `trace`, where the HTTP library would log the bytes it sends.

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
