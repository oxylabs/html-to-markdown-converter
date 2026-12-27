# htm

`htm` turns HTML into clean Markdown. By default it keeps only the page's main content (`llm` mode), so a page costs a fraction of the tokens in an LLM, a RAG pipeline or an agent. `--mode full` keeps the whole page. `htm mcp` runs it as an MCP server for agents.

```sh
htm page.html                                # the main content, to standard output
htm page.html -o page.md                     # to a file (--force replaces one that exists)
htm page.html --mode full                    # the whole page
htm page.html --json                         # the whole result as JSON
curl -s https://sandbox.oxylabs.io/products/1 | htm --url https://sandbox.oxylabs.io/products/1   # piped HTML
htm https://sandbox.oxylabs.io/products/1    # fetch the page through the Oxylabs Web API (optional, needs a key)
htm mcp                                      # the MCP server, for an MCP client to start
```

`--url` is optional. It is the page's address, used to make relative links absolute, as the metadata's `url` (the front matter's `source`), and as the page `--refetch` fetches again.

## Install

Pick one:

```sh
pipx install html-to-markdown-converter                  # or: uv tool install html-to-markdown-converter
npm install -g html-to-markdown-converter
cargo install html-to-markdown-converter --features cli  # built from source, Rust 1.95+
```

Each puts `htm` (and its MCP server) on your `PATH`. `pip install html-to-markdown-converter` in a virtual environment gives `htm` too, while that environment is active. The Python and Node.js packages are prebuilt for Linux (glibc and musl), macOS and Windows, on x86-64 and ARM64, and need Python 3.10+ or Node.js 22+.

To run `htm` without installing it, `uvx` and `npx -y` download it into their cache on first use:

```sh
uvx html-to-markdown-converter page.html
npx -y html-to-markdown-converter page.html
```

In a checkout of the repository, `cargo install --path crates/core --features cli --locked` builds it with the repository's pinned Rust version and locked dependencies, as the packages are built.

> [!NOTE]
> Eternal Terminal's Homebrew formula also installs a command named `htm`. With both installed, the one first on `PATH` runs; `which -a htm` lists them.

## Input and output

- `INPUT` is an HTML file, `-` for standard input (the default when input is piped), or an `http(s)` URL.
- The input is read as bytes and its encoding detected from the page; `--charset` overrides it. Broken HTML is never an error.
- Standard output carries only the Markdown (or the JSON): UTF-8 with LF line endings on every system.
- Warnings and errors go to standard error as `warning[<code>]: …` and `error[<code>]: …`. With `--json`, an error is printed as JSON to standard output instead, `{"error": {"code": …, "message": …}}`, with the same exit code; a usage error's code is `usage`. An unknown flag, or a value that is not one of a flag's choices, is reported as `error: …` with the usage (exit code 2); a number flag's value that is not a number it takes is `error[invalid_option]`. `--quiet` hides the warnings, except the one that says a refetch failed (`fallback_failed`).
- `-o` writes into a folder that exists; it creates none. It never replaces a file unless `--force` is given, and never the input file itself. With it, the new file is written whole first, and a symbolic link is replaced itself, not the file it points to. The folder, whether a file can be made in it, the name (a path that ends in `/` names a folder) and an existing file are checked before anything is read or fetched, so a wrong path costs no request.

## Which mode?

Start with `llm`, the default. It suits articles, docs, product pages, listings, search results, forum threads and tables. Use `--mode full` to keep everything on the page, menus, footers and sidebars included, or when `llm` left out something you need. For fewer tokens still: `--max-tokens N`, `--links text`, `--images drop`.

## Options

| Flag | What it does | `llm` default | `full` default |
|---|---|---|---|
| `-m, --mode` | `llm` (main content) or `full` (whole page) | | |
| `-o, --output FILE` | write to a file instead of standard output | | |
| `--force` | replace the `--output` file if it exists | | |
| `-u, --url URL` | the page's address: makes relative links absolute; the page `--refetch` fetches | | |
| `--json` | print the whole result as JSON: Markdown, metadata, signals, warnings (for a page that needs fetching again, one warning names `--refetch`); an error as JSON too | | |
| `--max-tokens N` | cut `llm` output after the last whole block that fits (inside the first block if it alone is too long; empty if not even its first words fit; a list or table that does not fit keeps its first whole items or rows). The front matter is left out unless the first block of content fits too | none | none |
| `--links` | `keep`, `clean` (tracking parameters removed; in-page links, and image-file links around images shown as alt text, written as their text), `text` (link text only) | `clean` | `keep` |
| `--images` | `keep`, `with_alt`, `alt` (alt text only), `drop` | `alt` | `keep` |
| `--metadata`, `--no-metadata` | start with the title, description and URL as YAML front matter | on | off |
| `-q, --quiet` | hide warnings | | |
| `--charset LABEL` | the input's encoding, such as `windows-1251` | detected | detected |
| `--http-status CODE` | the HTTP status you got for the page: helps spot block and error pages | | |
| `--max-input-bytes N` | the largest input accepted (at most 1 GiB) | 32 MiB | 32 MiB |
| `--max-depth N` | the deepest nesting kept as structure, 1 to 1024 | 512 | 512 |
| `--refetch` | fetch the page (`--url`) again if the HTML is not its content | | |
| `--js-render` | render JavaScript on every request | when needed | when needed |
| `--location CC` | fetch from this country, such as `DE` | | |
| `--max-requests 1-3` | the most requests per page | 3 | 3 |

> [!WARNING]
> On 6,000 real test pages, converting a page of 256 KiB or more took at most 23 times its size in memory (14 times from 1 MiB up). Raise `--max-input-bytes` with care.

## Blocked and empty pages

`--json` prints the result with its signals. `signals.verdict` says what the HTML is: `ok`, `thin`, `empty`, `js_shell`, `challenge` (a verification page, such as a CAPTCHA), `access_denied`, `rate_limited` or `error_page`. `signals.refetch` is true for the verdicts that fetching again can fix: `empty`, `js_shell`, `challenge`, `access_denied` and `rate_limited`. The Markdown is printed either way. Binary data, such as a page saved still compressed, an image or a PDF, is not converted: it is the error `binary_input`, and `-o` writes nothing.

Pass the HTTP status you got: it often decides the verdict. A short page that shows a verification check is `challenge`, also when served with 403 or 503. Otherwise 401 or 403 is `access_denied` and 429 is `rate_limited` at any length. 404 or 410 is an error page, and so is a 5xx on a short page; error pages are never fetched again. [Results](results.md) lists every verdict.

```sh
status=$(curl -s -o page.html -w '%{http_code}' https://sandbox.oxylabs.io/products/1)
htm page.html --url https://sandbox.oxylabs.io/products/1 --http-status "$status" --json
```

## Fetching pages

Fetching is optional. `htm` can fetch a page through the [Oxylabs Web API](https://oxylabs.io/products/web-api); each request uses Web API credit, so it happens only when you ask.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

```sh
htm https://sandbox.oxylabs.io/products/1     # always fetched
curl -s https://sandbox.oxylabs.io/products/1 | htm --url https://sandbox.oxylabs.io/products/1 --refetch   # fetched only if the HTML is not the page's content
```

- The key comes from `OXYLABS_WEB_API_KEY`, or a `.env` file in the current directory or the nearest parent that has one. There is no flag for it, and it is read only for a URL or `--refetch`.
- At most 3 requests per page (`--max-requests`). Error pages (404, 500) are never fetched again.
- `--js-render` renders JavaScript on every request; `--location DE` fetches from that country.
- `--js-render`, `--location` and `--max-requests` apply only when a page is fetched (a URL as input, or `--refetch`). Otherwise they do nothing, though a bad value is still an error.
- With `--refetch`, a failed fetch is a warning and you get your HTML's conversion. With a URL as input, it is an error.
- How pages are fetched, in detail: [fetching guide](fetch.md).

| Variable | |
|---|---|
| `OXYLABS_WEB_API_KEY` | the key |
| `HTM_OXYLABS_TIMEOUT_SECS` | the time one request may take, 1 to 3600 seconds (180) |
| `HTM_OXYLABS_RATE_LIMIT` | the most requests per time, such as `100/1h` (units `s`, `m`, `h`) |
| `HTTPS_PROXY`, `ALL_PROXY`, `HTTP_PROXY`, `NO_PROXY` | an `http` or `https` proxy for the connection to the Web API (SOCKS is not supported), for a network without direct internet access (such as a company network): the first of the three that is set, not used for the hosts in `NO_PROXY`. Oxylabs still fetches the page itself. A value without a scheme is taken as a host (`proxy:8080` is `http://proxy:8080`); one that cannot be read as an `http` or `https` proxy URL is an error |

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success, warnings and blocked-page signals included |
| 1 | Runtime failure: the input cannot be read or the output written (`io_error`, also when `-o` names an existing file), `input_too_large`, binary data (`binary_input`), a URL without a key (`fallback_not_configured`), or a failed Oxylabs Web API request |
| 2 | Usage error: an unknown flag, `invalid_option` or `invalid_url` (`htm mcp` exits 1 when one of its environment settings is invalid) |

## MCP server

`htm mcp` runs a local MCP server on standard input and output, for an MCP client to start. Its tools are `convert` (returns the Markdown) and `convert_to_file` (writes it to a file); `htm skill` prints the agent skill that explains them. Setup for each client is in the [MCP guide](mcp.md).

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
