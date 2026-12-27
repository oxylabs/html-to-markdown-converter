[![HTML to Markdown](HTML-to-Markdown-banner.png)](https://oxylabs.io/products/web-api?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&utm_campaign=banner&groupid=877)

<p align="left">
  <a href="https://oxylabs.io/?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&utm_campaign=banner&groupid=877"><img src="https://img.shields.io/badge/%F0%9F%9A%80_Get_Started-FF6B35?style=for-the-badge" alt="Get started"></a>
  <a href="https://developers.oxylabs.io/products/web-api?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&utm_campaign=banner&groupid=877"><img src="https://img.shields.io/badge/%F0%9F%93%9A_Documentation-4A90E2?style=for-the-badge" alt="Documentation"></a>
  <a href="https://dashboard.oxylabs.io/?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&utm_campaign=banner&groupid=877"><img src="https://img.shields.io/badge/%F0%9F%93%8A_Dashboard-2EA44F?style=for-the-badge" alt="Dashboard"></a>
  <a href="https://discord.gg/Pds3gBmKMH"><img src="https://img.shields.io/badge/%F0%9F%92%AC_Discord-5865F2?style=for-the-badge" alt="Discord"></a>
  <a href="https://www.youtube.com/@oxylabs"><img src="https://img.shields.io/badge/%E2%96%B6%EF%B8%8F_YouTube-FF0000?style=for-the-badge" alt="YouTube"></a>
</p>

<p align="left">
  <a href="bindings/python/README.md"><img src="https://img.shields.io/badge/Python-3.10%2B-007ec6" alt="Python 3.10+"></a>
  <a href="bindings/node/README.md"><img src="https://img.shields.io/badge/Node.js-22%2B-007ec6" alt="Node.js 22+"></a>
  <a href="crates/core/README.md"><img src="https://img.shields.io/badge/Rust-1.95%2B-007ec6" alt="Rust 1.95+"></a>
  <a href="bindings/go/README.md"><img src="https://img.shields.io/badge/Go-1.26%2B-007ec6" alt="Go 1.26+"></a>
  <a href="bindings/dotnet/README.md"><img src="https://img.shields.io/badge/.NET-10%2B-007ec6" alt=".NET 10+"></a>
  <a href="bindings/java/README.md"><img src="https://img.shields.io/badge/Java-17%2B-007ec6" alt="Java 17+"></a>
  <a href="bindings/ruby/README.md"><img src="https://img.shields.io/badge/Ruby-3.3%2B-007ec6" alt="Ruby 3.3+"></a>
  <a href="bindings/php/README.md"><img src="https://img.shields.io/badge/PHP-8.3%2B-007ec6" alt="PHP 8.3+"></a>
  <a href="docs/mcp.md"><img src="https://img.shields.io/badge/MCP-server-007ec6" alt="MCP server"></a>
  <a href="docs/cli.md"><img src="https://img.shields.io/badge/CLI-htm-007ec6" alt="Command line"></a>
  <a href="#license"><img src="https://img.shields.io/badge/License-MIT%20or%20Apache--2.0-007ec6" alt="License: MIT or Apache-2.0"></a>
</p>

# HTML to Markdown

Oxylabs HTML to Markdown is an open-source HTML to Markdown converter for AI workflows, web scraping pipelines and documentation. It turns a web page into clean Markdown in milliseconds: by default it keeps only the main content and leaves out menus, ads and footers, so the page costs far fewer tokens in an LLM. Use it as a library in Python, Node.js, Rust, Go, .NET, Java, Ruby or PHP, as the `htm` command, or as an MCP server for AI agents. When a page didn't return its content, it can fetch the page again through [Oxylabs Web API](https://oxylabs.io/products/web-api?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&groupid=877).

> Part of the Oxylabs Web API family. See the main Web API repository: **[Web API repository](https://github.com/oxylabs/web-api)**

## Table of contents

- [What HTML to Markdown does](#what-html-to-markdown-does)
- [How HTML to Markdown works with Web API](#how-html-to-markdown-works-with-web-api)
- [Code examples](#code-examples)
- [Request parameters](#request-parameters)
- [Output samples](#output-samples)
- [How HTML to Markdown differs from other converters](#how-html-to-markdown-differs-from-other-converters)
- [Practical use cases](#practical-use-cases)
- [Why choose Oxylabs](#why-choose-oxylabs)
- [FAQ](#faq)
- [Learn more](#learn-more)
- [Contact us](#contact-us)
- [License](#license)

## What HTML to Markdown does

Convert HTML to Markdown from a file, a string, piped input or a URL. You get back Markdown, plus the page's metadata and a verdict on whether the HTML really holds the page's content.

- **Two modes.** `llm` mode (the default) keeps the main content: articles, docs, product pages, listings, forum threads and tables. `full` mode keeps the whole page, menus and footers included.
- **Fewer tokens.** Scripts, styles and hidden elements are always removed. In `llm` mode, tracking parameters are removed from links and images become their alt text. You can also cut the output to a token budget with `max_tokens`.
- **Broken HTML is never an error.** The converter parses HTML the way a browser does and detects the page's encoding.
- **Tables kept.** Simple tables become pipe tables. Tables with merged cells stay as clean HTML, so no data is lost.
- **Page metadata.** Title, description, language, canonical URL, Open Graph and JSON-LD, with optional YAML front matter at the top of the Markdown.
- **Detection of pages without content.** Every result says whether the HTML is the real page or an empty page, a JavaScript app shell, a verification page, an access-denied page, a rate-limit page or an error page.
- **Optional fetching through Oxylabs Web API.** Convert a URL directly, or fetch a page again when the HTML you have isn't its content.
- **Same output everywhere.** One Rust core runs in every package, so the same input gives the same Markdown in all eight languages, on the command line and from the MCP server.

The output is CommonMark 0.31.2 with pipe tables, in UTF-8 with LF line endings.

## How HTML to Markdown works with Web API

The conversion itself runs locally, in your code, with no network or file access. Oxylabs Web API comes in only when a page has to be fetched: when you convert a URL, or when you turn on refetching for HTML that isn't the page's content.

```mermaid
%%{init: {"themeVariables": {"lineColor": "#23E6A8", "edgeLabelBackground": "#0B3B2E"}}}%%
flowchart LR
    HTML(["Your HTML"])

    subgraph PARSE["Decode and parse"]
        direction TB
        P1["Detect encoding"] --> P2["Parse like a browser"] --> P3["Drop hidden elements"]
    end

    CHECK{{"Empty, JS-only,<br>CAPTCHA, access denied<br>or rate-limited?"}}
    FETCH{"Fetch<br>enabled?"}
    MODE{"Mode"}
    LLM["Strip JS, CSS, menus,<br>ads, footers, popups"]
    FULL["Strip JS and CSS"]
    OUT["Markdown,<br>metadata, signals"]
    URL(["Your URL"])
    API["Fetch via<br>Oxylabs Web API"]

    HTML --> PARSE
    PARSE --> CHECK
    CHECK ~~~ MODE
    CHECK -->|no| MODE
    CHECK -->|yes| FETCH
    FETCH -->|false| MODE
    MODE -->|LLM| LLM
    MODE -->|FULL| FULL
    LLM --> OUT
    FULL --> OUT
    FETCH -->|true| API
    URL --> API
    API --> PARSE
    classDef entry fill:#9CCFBB,stroke:#5E9C84,stroke-width:1px,color:#13261F,font-weight:bold
    class HTML,URL entry
    linkStyle default stroke:#23E6A8,stroke-width:2px,color:#FFFFFF
    linkStyle 4 stroke:none,stroke-width:0
```

1. **Decode and parse.** The converter detects the encoding, parses the HTML like a browser and drops hidden elements.
2. **Check the page.** It decides whether the HTML is the page's content and sets `signals.verdict`.
3. **Fetch, if you asked for it.** If the verdict says another fetch can help and refetching is on, it fetches the page through Web API and converts that instead.
4. **Convert.** `llm` mode keeps the main content; `full` mode keeps everything but scripts and styles.
5. **Return the result.** You get the Markdown, the metadata, the signals and any warnings.

### Page verdicts

| Verdict | What it means | Fetch again? |
|---|---|---|
| `ok` | The page has its content: 500 or more characters of visible text | No |
| `thin` | A short page, or part of one: fewer than 500 characters | No |
| `empty` | Fewer than 50 characters of visible text, or no input | Yes |
| `js_shell` | An app that only JavaScript fills, such as an empty `<div id="root">` | Yes |
| `challenge` | A verification page that asks the visitor to pass a check | Yes |
| `access_denied` | A refusal, such as status 401 or 403 | Yes |
| `rate_limited` | Too many requests, such as status 429 | Yes |
| `error_page` | The page doesn't exist or failed, such as status 404 | No |

`signals.refetch` is `true` for the verdicts marked "Yes". Pass the HTTP status you got for the page (`http_status`) when you have it: it often decides the verdict. All verdicts, reasons and warnings are in [Signals and warnings](docs/results.md).

### How a page is fetched

- **Two ways to fetch.** Converting a URL always fetches it. Refetching converts the HTML you have and fetches the page only when that HTML isn't its content.
- **At most 3 requests per page.** The first request is plain, or renders JavaScript when the HTML is an app shell. If the page stays empty or an app shell, the next request renders JavaScript, and the last fetches from the country of the page's domain.
- **You can steer it.** `js_render` renders JavaScript on every request, `location` (such as `DE`) fetches from that country, and `max_requests` (1 to 3) caps the requests.
- **Error pages are never fetched again.** A 404 or 500 means the page isn't there.
- **A failed refetch isn't an error.** You get a `fallback_failed` warning and the conversion of your own HTML. A failed URL conversion is an error.
- **Each request uses Web API credit.** Without a key, nothing is fetched and everything else works the same.

The key comes from `OXYLABS_WEB_API_KEY`, in the environment or a `.env` file in the current directory or the nearest parent directory that has one. To get one, create a Web API instance in the [Oxylabs dashboard](https://dashboard.oxylabs.io/?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&groupid=877) and copy its key. The key is sent only in the `Authorization` header and never appears in results, errors or logs. More in the [fetching guide](docs/fetch.md).

## Code examples

### Install

> [!NOTE]
> The packages are not on the public registries yet. Until they are, build the `htm` command from source with Rust: `cargo install --git https://github.com/oxylabs/html-to-markdown-converter html-to-markdown-converter --features cli --locked`

The packages for every language but Rust come prebuilt for Linux, macOS and Windows, on x86-64 and ARM64 (PHP on Windows: x86-64 only). The `htm` command and the MCP server come with the Python, Node.js and Rust packages.

**Python 3.10+:** the library, with the `htm` command and the MCP server. [Guide](bindings/python/README.md)

```sh
pip install html-to-markdown-converter
# or
uv add html-to-markdown-converter
```

**Node.js 22+:** the library, with the `htm` command and the MCP server. [Guide](bindings/node/README.md)

```sh
npm install html-to-markdown-converter
```

**Rust 1.95+:** the crate, with optional fetching and command line. [Guide](crates/core/README.md)

```sh
cargo add html-to-markdown-converter
# with fetching:
cargo add html-to-markdown-converter --features fetch
```

**Go 1.26+:** the module, with no cgo or C compiler needed ([except on Alpine](bindings/go/README.md#platform-notes)). [Guide](bindings/go/README.md)

```sh
go get github.com/oxylabs/html-to-markdown-converter-go
```

**.NET 10+:** the NuGet package. [Guide](bindings/dotnet/README.md)

```sh
dotnet add package Oxylabs.HtmlToMarkdownConverter
```

**Java 17+:** the Maven Central package. For Gradle, use `com.oxylabs:html-to-markdown-converter:0.1.0`. [Guide](bindings/java/README.md)

```xml
<dependency>
    <groupId>com.oxylabs</groupId>
    <artifactId>html-to-markdown-converter</artifactId>
    <version>0.1.0</version>
</dependency>
```

**Ruby 3.3+:** the gem. [Guide](bindings/ruby/README.md)

```sh
gem install html-to-markdown-converter
```

**PHP 8.3+:** the Composer package, which needs PHP's FFI extension. [Guide](bindings/php/README.md)

```sh
composer require oxylabs/html-to-markdown-converter
```

**Command line:** the `htm` command and the MCP server, installed globally. [Guide](docs/cli.md)

```sh
pipx install html-to-markdown-converter
# or
uv tool install html-to-markdown-converter
# or
npm install -g html-to-markdown-converter
# or
cargo install html-to-markdown-converter --features cli
```

### Python

```python
from html_to_markdown_converter import convert, convert_url

html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>"

print(convert(html))                                  # main content
print(convert(html, mode="full"))                     # whole page
print(convert(html).metadata.title)                   # title
print(convert_url("https://sandbox.oxylabs.io/products/1"))   # fetch a URL (needs a key)
```

To fetch a page again only when your HTML isn't its content, pass its `url` and turn on `refetch`:

```python
result = convert(html, url="https://sandbox.oxylabs.io/products/1", refetch=True)
result.source.kind                # "oxylabs" when it was fetched, "input" otherwise
```

### Node.js

```js
import { convert, convertUrl } from 'html-to-markdown-converter'

const html = '<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>'

console.log(String(convert(html)))                    // main content
console.log(String(convert(html, { mode: 'full' })))  // whole page
console.log(convert(html).metadata.title)             // title
console.log(String(await convertUrl('https://sandbox.oxylabs.io/products/1')))   // fetch a URL (needs a key)
```

Refetching is async in Node.js: use `convertAsync(html, { url, refetch: true })`.

### Rust

```rust
use html_to_markdown_converter::{Mode, Options, convert};

fn main() -> Result<(), html_to_markdown_converter::Error> {
    let html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>";
    println!("{}", convert(html, &Options::new())?);                         // main content
    println!("{}", convert(html, &Options::new().with_mode(Mode::Full))?);   // whole page
    println!("{:?}", convert(html, &Options::new())?.metadata().title());    // title
    Ok(())
}
```

With the `fetch` feature:

```rust,ignore
use html_to_markdown_converter::Options;
use html_to_markdown_converter::fetch::Client;

let client = Client::from_env()?;   // the key from OXYLABS_WEB_API_KEY
let page = client.convert_url("https://sandbox.oxylabs.io/products/1", &Options::new())?;
```

### Go

```go
package main

import (
	"fmt"
	"log"

	htm "github.com/oxylabs/html-to-markdown-converter-go"
)

func main() {
	html := `<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>`

	res, err := htm.Convert(html, nil) // main content
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(res)
	fmt.Println(res.Metadata.Title) // title

	whole, err := htm.Convert(html, &htm.Options{Mode: htm.ModeFull}) // whole page
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(whole)

	page, err := htm.ConvertURL("https://sandbox.oxylabs.io/products/1", nil) // fetch a URL (needs a key)
	if err != nil {
		log.Fatal(err)
	}
	fmt.Println(page)
}
```

To refetch, set `URL` and `Fetch: htm.Fetch{Refetch: true}` in the options.

### .NET

```csharp
using Oxylabs.HtmlToMarkdownConverter;

string html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>";

Console.WriteLine(HtmlConverter.Convert(html));                                          // main content
Console.WriteLine(HtmlConverter.Convert(html, new ConvertOptions { Mode = Mode.Full })); // whole page
Console.WriteLine(HtmlConverter.Convert(html).Metadata.Title);                           // title
Console.WriteLine(HtmlConverter.ConvertUrl("https://sandbox.oxylabs.io/products/1"));    // fetch a URL (needs a key)
```

To refetch, set `Url` in `ConvertOptions` and pass `new FetchOptions { Refetch = true }` as the next argument.

### Java

```java
import com.oxylabs.htmltomarkdown.*;

public class Example {
    public static void main(String[] args) {
        String html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>";

        System.out.println(HtmlToMarkdown.convert(html).markdown());                      // main content
        System.out.println(HtmlToMarkdown.convert(html,
                ConvertOptions.builder().mode(Mode.FULL).build()).markdown());            // whole page
        System.out.println(HtmlToMarkdown.convert(html).metadata().title().orElse(""));   // title
        System.out.println(HtmlToMarkdown.convertUrl(
                "https://sandbox.oxylabs.io/products/1").markdown());                     // fetch a URL (needs a key)
    }
}
```

To refetch, add `.url("…").refetch(true)` to the options builder.

### Ruby

```ruby
require "html_to_markdown_converter"

html = "<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>"

puts HtmlToMarkdownConverter.convert(html)                  # main content
puts HtmlToMarkdownConverter.convert(html, mode: :full)     # whole page
puts HtmlToMarkdownConverter.convert(html).metadata.title   # title
puts HtmlToMarkdownConverter.convert_url("https://sandbox.oxylabs.io/products/1")   # fetch a URL (needs a key)
```

To refetch, pass `url:` and `refetch: true` to `convert`.

### PHP

```php
<?php

require 'vendor/autoload.php';

use Oxylabs\HtmlToMarkdown\ConvertOptions;
use Oxylabs\HtmlToMarkdown\HtmlToMarkdown;
use Oxylabs\HtmlToMarkdown\Mode;

$html = '<title>New wing</title><main><h1>New wing</h1><p>Opens on Saturday.</p></main>';

echo HtmlToMarkdown::convert($html), "\n";                                          // main content
echo HtmlToMarkdown::convert($html, new ConvertOptions(mode: Mode::Full)), "\n";    // whole page
echo HtmlToMarkdown::convert($html)->metadata->title, "\n";                         // title
echo HtmlToMarkdown::convertUrl('https://sandbox.oxylabs.io/products/1'), "\n";     // fetch a URL (needs a key)
```

To refetch, pass `url` and `refetch: true` to `ConvertOptions`. On a web server, PHP needs [FFI turned on](bindings/php/README.md#enabling-ffi) first.

### Command line

```sh
htm page.html                                 # main content
htm page.html --mode full                     # whole page
htm page.html --json                          # the result as JSON: Markdown, title, signals
htm page.html -o page.md                      # save to a file
htm https://sandbox.oxylabs.io/products/1     # fetch a URL (needs a key)
curl -s https://sandbox.oxylabs.io/products/1 | htm --url https://sandbox.oxylabs.io/products/1 --refetch   # fetch again only if needed
```

### AI agents (MCP server)

`htm mcp` runs a local MCP server with two tools. Each takes a `url`, a `path` to an HTML file, or `html` text:

- `convert` returns the Markdown.
- `convert_to_file` writes it to a `.md` file.

Claude Code:

```sh
claude mcp add --env OXYLABS_WEB_API_KEY="$OXYLABS_WEB_API_KEY" --transport stdio html-to-markdown -- htm mcp
```

Claude Desktop, Cursor and other `mcpServers` clients:

```json
{
  "mcpServers": {
    "html-to-markdown": {
      "command": "uvx",
      "args": ["html-to-markdown-converter", "mcp"],
      "env": {
        "OXYLABS_WEB_API_KEY": "your key"
      }
    }
  }
}
```

To run the server without installing anything first, use `uvx html-to-markdown-converter mcp` or `npx -y html-to-markdown-converter mcp`. The key is needed only for `url`. The [MCP guide](docs/mcp.md) covers each client, file access and using it with the [Oxylabs Web API MCP server](https://github.com/oxylabs/web-api-mcp).

## Request parameters

The options have the same names in every package, in each language's style: `max_tokens` in Python, Ruby and JSON, `maxTokens` in Node.js, Java and PHP, `MaxTokens` in Go and .NET, `with_max_tokens` in Rust and `--max-tokens` on the command line. The full list is in the [options schema](schema/options.schema.json).

### Conversion options

| Option | What it does | `llm` default | `full` default |
|---|---|---|---|
| `mode` | `llm` (main content, the default) or `full` (whole page) | | |
| `url` | The page's address: makes relative links absolute, and is the page refetching fetches | none | none |
| `links` | `keep`, `clean` (no tracking parameters or in-page links) or `text` (link text only) | `clean` | `keep` |
| `images` | `keep`, `with_alt` (only images with alt text), `alt` (alt text only) or `drop` | `alt` | `keep` |
| `metadata_header` | Start with the title, description and URL as YAML front matter | on | off |
| `max_tokens` | Cut `llm` output to fit this many tokens | none | none |
| `http_status` | The HTTP status you got for the page: helps spot block and error pages | none | none |
| `charset` | The encoding of byte input, such as `windows-1251` | detected | detected |
| `max_input_bytes` | The largest input accepted | 32 MiB | 32 MiB |
| `max_depth` | The deepest nesting kept as structure, 1 to 1024 | 512 | 512 |

### Fetching options

These apply only when a page is fetched: a URL as input, or refetching.

| Option | What it does | Default |
|---|---|---|
| `refetch` | Fetch the page (`url`) again through Web API if the HTML isn't its content | off |
| `js_render` | Render JavaScript on every request | when needed |
| `location` | Fetch from this country, a two-letter code such as `DE` | none |
| `max_requests` | The most requests for one page, 1 to 3 | 3 |

### Environment variables

All are optional. `OXYLABS_WEB_API_KEY` can also come from a `.env` file; the others are read only from the environment. [`.env.example`](.env.example) lists every setting.

| Variable | What it does | Default |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | The Web API key; without it, nothing is fetched | none |
| `HTM_OXYLABS_TIMEOUT_SECS` | How long one request may take, 1 to 3600 seconds | 180 |
| `HTM_OXYLABS_RATE_LIMIT` | The most requests per time, such as `100/1h` | none |
| `HTM_ALLOWED_DIRS` | MCP server: extra folders the tools may read and write | none |
| `HTM_MCP_TIMEOUT_SECS` | MCP server: how long a fetching call may take, in seconds | 180 |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY`, `NO_PROXY` | An `http` or `https` proxy for the connection to Web API, for networks without direct internet access (SOCKS is not supported) | none |

## Output samples

All samples below come from the `htm` command. This product page has navigation, a promo banner, related products and a footer around the content:

<details>
<summary>Input: <code>page.html</code></summary>

```html
<!doctype html>
<html lang="en">
<head>
<title>Wireless Headphones X2 | Example Store</title>
<meta name="description" content="Noise-cancelling wireless headphones with 30-hour battery life.">
</head>
<body>
<header><nav><a href="/">Home</a> <a href="/deals">Deals</a> <a href="/cart">Cart</a> <a href="/login">Sign in</a></nav></header>
<div class="ad-banner">Free shipping on orders over $50! <a href="/promo?utm_source=banner">Shop now</a></div>
<main>
<h1>Wireless Headphones X2</h1>
<p>The X2 blocks outside noise and plays for up to <strong>30 hours</strong> on one charge. Fold them flat for travel, and switch between two paired devices without reconnecting. The ear cushions use memory foam, and the case doubles as a charging dock. Three microphones keep your voice clear on calls, even on a busy street, and a quick five-minute charge adds about two hours of listening.</p>
<img src="/img/x2.jpg" alt="Black X2 headphones, folded">
<h2>Specifications</h2>
<table>
<thead><tr><th>Spec</th><th>Value</th></tr></thead>
<tbody>
<tr><td>Battery life</td><td>30 hours</td></tr>
<tr><td>Weight</td><td>250 g</td></tr>
<tr><td>Bluetooth</td><td>5.3</td></tr>
</tbody>
</table>
<p>Price: <b>$129.99</b>. <a href="/reviews?utm_source=page&ref=x2">Read 214 reviews</a>.</p>
</main>
<aside><h3>You may also like</h3><ul><li><a href="/p/x1">Headphones X1</a></li><li><a href="/p/case">Travel case</a></li></ul></aside>
<footer><p>© 2026 Example Store</p><a href="/privacy">Privacy</a> <a href="/terms">Terms</a></footer>
</body>
</html>
```

</details>

### `llm` mode (default)

```sh
htm page.html --url https://shop.example.com/p/x2
```

```markdown
---
title: "Wireless Headphones X2 | Example Store"
description: "Noise-cancelling wireless headphones with 30-hour battery life."
source: "https://shop.example.com/p/x2"
---

# Wireless Headphones X2

The X2 blocks outside noise and plays for up to **30 hours** on one charge. Fold them flat for travel, and switch between two paired devices without reconnecting. The ear cushions use memory foam, and the case doubles as a charging dock. Three microphones keep your voice clear on calls, even on a busy street, and a quick five-minute charge adds about two hours of listening.

Black X2 headphones, folded

## Specifications

| Spec | Value |
| --- | --- |
| Battery life | 30 hours |
| Weight | 250 g |
| Bluetooth | 5.3 |

Price: **$129.99**. [Read 214 reviews](https://shop.example.com/reviews?ref=x2).
```

The navigation, banner, related products and footer are gone, the image is its alt text, and the tracking parameter is removed from the review link.

### `full` mode

```sh
htm page.html --url https://shop.example.com/p/x2 --mode full
```

`full` mode keeps the whole page, with images and links as written and no front matter:

```markdown
[Home](https://shop.example.com/) [Deals](https://shop.example.com/deals) [Cart](https://shop.example.com/cart) [Sign in](https://shop.example.com/login)

Free shipping on orders over $50! [Shop now](https://shop.example.com/promo?utm_source=banner)

# Wireless Headphones X2

…

![Black X2 headphones, folded](https://shop.example.com/img/x2.jpg)

…

### You may also like

- [Headphones X1](https://shop.example.com/p/x1)
- [Travel case](https://shop.example.com/p/case)

© 2026 Example Store

[Privacy](https://shop.example.com/privacy) [Terms](https://shop.example.com/terms)
```

### JSON result

`--json` on the command line, `result.to_dict()` in Python, `JSON.stringify(result)` in Node.js, `serde_json::to_string(&result)` in Rust, `result.ToJson()` in .NET, `result.to_json` in Ruby and `$result->toJson()` in PHP give the same JSON ([schema](schema/result.schema.json)). Go and Java return the same fields as typed values. Here, the Markdown is shortened:

```json
{
  "schema_version": 1,
  "mode": "llm",
  "markdown": "---\ntitle: \"Wireless Headphones X2 | Example Store\"\n…",
  "metadata": {
    "title": "Wireless Headphones X2 | Example Store",
    "description": "Noise-cancelling wireless headphones with 30-hour battery life.",
    "language": "en",
    "canonical_url": null,
    "url": "https://shop.example.com/p/x2",
    "open_graph": {},
    "json_ld": []
  },
  "signals": {
    "verdict": "ok",
    "refetch": false,
    "visible_text_chars": 649,
    "reasons": []
  },
  "warnings": [],
  "token_count": 236,
  "tokenizer": "estimate-v1",
  "truncated": false,
  "source": {
    "kind": "input",
    "final_url": null,
    "request_id": null,
    "requests": 0
  }
}
```

Token counts are an estimate, calibrated on OpenAI's `o200k_base` tokenizer.

### A page without its content

When the HTML isn't the page, the Markdown is still returned, and the signals say so:

```sh
htm denied.html --url https://example.com/ --http-status 403 --json
```

```json
{
  "signals": {
    "verdict": "access_denied",
    "refetch": true,
    "visible_text_chars": 46,
    "reasons": [
      { "code": "access_denied_title", "detail": "title contains \"access denied\"" },
      { "code": "access_denied_text", "detail": "text contains \"you don't have permission to access\"" },
      { "code": "http_status", "detail": "403" },
      { "code": "visible_text_chars", "detail": "46" }
    ]
  },
  "warnings": [
    { "code": "content_unusable", "message": "the HTML looks like an access-denied page (title contains \"access denied\")", "count": 1 },
    { "code": "fallback_not_configured", "message": "fetch the page again yourself, or refetch it through the Oxylabs Web API with --refetch (it needs OXYLABS_WEB_API_KEY)", "count": 1 }
  ]
}
```

With `--refetch` and a key, the converter fetches the page through Web API, and `source.kind` becomes `"oxylabs"` with the request ID.

## How HTML to Markdown differs from other converters

Most HTML to Markdown converters translate every tag on the page. That's right for a whole document, but on a web page it keeps the menus, cookie banners and footers, which an LLM then pays for in tokens. This converter is built for web pages:

- **It finds the main content.** `llm` mode drops the boilerplate around the content, the way a browser's reader view does.
- **It tells you when the HTML isn't the page.** Most converters convert an access-denied page or an empty app shell without a word. This one returns a verdict and the reasons for it.
- **It can fetch the page again.** With a Web API key, pages that didn't return their content are fetched again, with JavaScript rendering or from another country when needed.
- **It gives the same output everywhere.** One core for eight languages, a command line and an MCP server.

<!-- comparison: written by the comparison report -->
6,000 real pages (up to 15.8 MB, median 189 KB), each converter with its default options, on an Apple M1 MacBook. Main content kept and boilerplate removed are measured on the 2,300 hand-labeled pages. Memory is per page, in a fresh process with its runtime: the median and the largest page.

| Converter | Main content kept | Boilerplate removed | Tokens saved vs. HTML | Average time | p50 | p95 | Memory per page |
|---|---:|---:|---:|---:|---:|---:|---:|
| html-to-markdown-converter, `llm` mode | 97.5% | 🏆 **97.3%** | 🏆 **96.6%** | 3.76 ms | 2.20 ms | 12.05 ms | 🏆 **6 MiB–151 MiB** |
| html-to-markdown-converter, `full` mode | 🏆 **100.0%** | 3.3% | 92.2% | 🏆 **3.12 ms** | 🏆 **1.88 ms** | 🏆 **9.84 ms** | 🏆 **6 MiB–133 MiB** |
| html-to-markdown (xberg-io) | 98.2% | 57.6% | 80.9% | 8.18 ms | 4.03 ms | 26.59 ms | 8 MiB–461 MiB |
| html-to-markdown (xberg-io), aggressive preset | 97.4% | 81.7% | 83.7% | 8.15 ms | 3.95 ms | 26.75 ms | 8 MiB–463 MiB |
| markdownify | 99.4% | 0.5% | 91.1% | 41.78 ms | 24.04 ms | 124.74 ms | 38 MiB–570 MiB |
| Turndown | 99.8% | 0.3% | 40.7% | 14.29 ms | 8.05 ms | 45.44 ms | 90 MiB–717 MiB |

Beyond speed and output quality, here's how the features compare:

| | html-to-markdown-converter | html-to-markdown (xberg-io) | markdownify | Turndown |
|---|:---:|:---:|:---:|:---:|
| Main-content extraction | ✅ | partly | ❌ | ❌ |
| Whole-page mode | ✅ | ✅ | ✅ | ✅ |
| MCP server | ✅ | ✅ | ❌ | ❌ |
| Command line | ✅ | ✅ | ✅ | ❌ |
| Supported languages | Python, Node.js, Rust, Go, C#, Java, Ruby, PHP | Rust, Python, Node.js, WASM, Java, Go, C#, PHP, Ruby, Elixir, R, Dart, Kotlin, Swift, Zig, C | Python | JavaScript |
| Page metadata | ✅ | ✅ | ❌ | ❌ |
| Blocked and empty page detection | ✅ | ❌ | ❌ | ❌ |
| CAPTCHA and verification page detection | ✅ | ❌ | ❌ | ❌ |
| Refetching blocked or empty pages | ✅ | ❌ | ❌ | ❌ |
| Token budget | ✅ | ❌ | ❌ | ❌ |
| Merged-cell tables kept | ✅ | partly | partly | ❌ |
| Plain-text output | ❌ | ✅ | ❌ | ❌ |
| Djot output | ❌ | ✅ | ❌ | ❌ |

Versions compared: html-to-markdown-converter 0.1.0 and html-to-markdown 4.1.1 (xberg-io; the Rust crate `html-to-markdown-rs`), both built with Rust 1.99.1; markdownify 1.2.4 on Python 3.15.2; Turndown 7.2.5 on Node.js 26.13.0.
<!-- /comparison -->

What it doesn't do: it doesn't run scripts or evaluate style sheets, and `llm` mode can drop reviews or bare-link items on some pages. See [known limitations](docs/known-limitations.md).

## Practical use cases

- **LLM and RAG pipelines.** Convert pages to Markdown before you chunk, embed or prompt with them, and keep the token count down with `llm` mode and `max_tokens`.
- **AI agents.** Give an agent the MCP server so it can read web pages and HTML files as Markdown, or save them as `.md` files.
- **Web scraping pipelines.** Turn the HTML your scraper collects into Markdown, and use the verdicts to find pages that came back empty, blocked or as an app shell.
- **Fetch and convert in one step.** Pair it with Oxylabs Web API to go from a URL to clean Markdown, with JavaScript rendering and country targeting when a page needs them.
- **Documentation and content migration.** Move HTML docs, help centers or blog posts to a Markdown-based site, with tables and code blocks kept.
- **Archiving and research.** Save pages as readable Markdown with their title, description and source URL at the top.

## Why choose Oxylabs

- **Open source and local.** The converter is free under MIT or Apache-2.0, and it runs in your own code.
- **Clean input for AI.** Main-content extraction and token budgets built for LLMs, RAG and agents.
- **Fetching built in.** When you need the live page, Oxylabs Web API handles JavaScript rendering and country targeting for you.
- **Built for agents.** An MCP server and an agent skill come with the converter, and it works next to the [Web API MCP server](https://github.com/oxylabs/web-api-mcp).
- **Pay for results, not attempts.** Web API charges for successfully delivered results. See [pricing](https://oxylabs.io/products/web-api/scrape/pricing?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&groupid=877).
- **Support around the clock.** 24/7 support, trusted by 15,000+ clients globally.

## FAQ

### How can I convert HTML to Markdown?

Install the converter and pass it your HTML. On the command line, run `htm page.html`. In Python, call `convert(html)`; in Node.js, `convert(html)`; in Rust, `convert(html, &Options::new())`. Go, .NET, Java, Ruby and PHP have a convert function too (see [Code examples](#code-examples)). By default you get the page's main content; use `full` mode to convert everything.

### Can I put HTML in Markdown?

Yes. CommonMark allows raw HTML inside Markdown, and many renderers, GitHub among them, display a safe subset of it. This converter does that itself for tables a pipe table can't show, such as tables with merged cells: it keeps them as clean HTML inside the Markdown.

### How to convert a webpage into Markdown?

If you have the page's HTML, convert it and pass the page's `url` so relative links become absolute: `htm page.html --url https://example.com/page`. To start from the address alone, set `OXYLABS_WEB_API_KEY` and run `htm https://example.com/page`, or call `convert_url` in Python or `convertUrl` in Node.js (every other language has its own version). The page is fetched through Oxylabs Web API and converted.

### Why do LLMs like Markdown?

Markdown keeps the structure that matters, such as headings, lists, tables and links, without the tags, attributes, scripts and styles of HTML. That means far fewer tokens for the same content, so more of a page fits in the context window and costs less. On 6,000 real pages, this converter's `llm` mode used 96.6% fewer tokens than the HTML.

### Is Markdown better than HTML?

For different jobs. HTML describes how a page looks and behaves in a browser. Markdown is plain text that people and LLMs read easily, and it's the usual format for READMEs, docs and notes. To read, store or feed a page to an LLM, Markdown is usually the better choice.

### Is Markdown still relevant?

Yes, more than ever. It's the format of READMEs on GitHub, most documentation sites and many note apps, and LLMs both read and write it. Converting HTML to Markdown is now a standard step in AI and RAG pipelines.

### Which programming languages are supported?

Python, Node.js, Rust, Go, .NET, Java, Ruby and PHP. All eight use the same Rust core, so they return the same Markdown for the same HTML. From any other language, you can run the `htm` command.

### Do I need an Oxylabs API key?

No. Converting HTML you already have needs no key and makes no network requests. A key is needed only to convert a URL or to fetch a page again, and each fetch uses Web API credit.

### What happens when a page is empty or blocked?

The converter still returns the Markdown, but `signals.verdict` says what the HTML is, such as `js_shell` or `access_denied`, and `signals.refetch` says whether another fetch can help. With refetching on, it fetches the page through Web API, at most 3 requests per page.

## Learn more

- [Web API repository](https://github.com/oxylabs/web-api) – the main overview of Web API: search, scrape, dedicated scrapers, and AI agent integrations.
- [Web API documentation](https://developers.oxylabs.io/products/web-api?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&groupid=877) – every endpoint and parameter.
- [Web API MCP server](https://github.com/oxylabs/web-api-mcp) – web search and page reading for AI agents.
- [Web API agent skills](https://github.com/oxylabs/web-api-skills) – skills that teach AI coding agents to use Web API.
- Guides in this repository: [command line](docs/cli.md), [MCP server](docs/mcp.md), [fetching pages](docs/fetch.md), [signals and warnings](docs/results.md), [known limitations](docs/known-limitations.md), [Python](bindings/python/README.md), [Node.js](bindings/node/README.md), [Rust](crates/core/README.md), [Go](bindings/go/README.md), [.NET](bindings/dotnet/README.md), [Java](bindings/java/README.md), [Ruby](bindings/ruby/README.md), [PHP](bindings/php/README.md) and [contributing](CONTRIBUTING.md).

## Contact us

If you have questions or need support, reach out at [support@oxylabs.io](mailto:support@oxylabs.io), or use the live chat in the [Oxylabs dashboard](https://dashboard.oxylabs.io/?utm_source=github&utm_medium=referral&utm_content=html-to-markdown-converter&groupid=877). When you report a problem with a fetched page, include the `source.request_id` from the result.

- Discord: [join the community](https://discord.gg/Pds3gBmKMH)
- YouTube: [Oxylabs](https://www.youtube.com/@oxylabs)

## License

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

---

<p align="center">
  <sub>Made by <a href="https://github.com/oxylabs">Oxylabs</a>. If this repository helped you, consider giving it a ⭐</sub>
</p>
