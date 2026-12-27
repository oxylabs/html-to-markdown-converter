# Signals and warnings

Every result says whether the HTML is the page's content (its **signals**) and what the conversion had to change or leave out (its **warnings**). The codes below are stable: the same in every language, and safe to branch on.

## Verdicts

`signals.verdict` is decided from the page's visible text, the signs a page shows, and the HTTP status: the one you pass, or for a page fetched through the Oxylabs Web API, the one its server answered with. "Visible text" counts the characters a reader would see, white space runs counted once; scripts, styles and hidden elements do not count.

| Verdict | When | `refetch` |
|---|---|---|
| `ok` | The page has its content: 500 or more characters of visible text, and no sign of the cases below | no |
| `thin` | Fewer than 500 characters of visible text, and no other sign: a short page, or part of one | no |
| `empty` | Fewer than 50 characters of visible text, or no input at all. A fragment (HTML with no doctype, `<html>`, `<head>` or `<body>` tag) that has some text is `thin` instead | yes |
| `js_shell` | An app that only JavaScript fills: on a page with little text, an empty root element (such as `<div id="root"></div>`) or wording that asks the visitor to turn on JavaScript, also in a `<noscript>`; or almost no text and three or more scripts | yes |
| `challenge` | A verification page: on a short page (under 2,000 characters), wording that asks the visitor to pass a check, or the words *captcha* or *challenge* in its markup, with corroborating signs; a status of 202, 403, 405 or 503 counts as one sign | yes |
| `access_denied` | A refusal: status 401 or 403 at any length, or refusal wording on a short page, also a "403 Forbidden" title on a page a server made (as for `error_page` below) | yes |
| `rate_limited` | Too many requests: status 429 at any length, or rate-limit wording on a short page | yes |
| `error_page` | The page does not exist or failed: status 404 or 410 at any length, a 5xx status on a short page, or, without a status, a short page whose title names the error: "Page not found", or a status ("404 Not Found", "HTTP 502", "522: Connection timed out") on a page a server made (no description, Open Graph, JSON-LD or canonical link, at most 10 links), so a post titled after a status is not one | no |

Verdicts are tried in this order: `challenge`, `access_denied`, `rate_limited`, `error_page`, `js_shell`, `empty`, `thin`, `ok`. So a 403 page that asks for a check is `challenge`, and a missing page served with 403 is `access_denied`. A short page has fewer than 2,000 characters of visible text. Wording in the visible text decides alone only when the page has no title or the wording is at least a fifth of its text; otherwise the title, the markup or the status must agree.

So a short page or a snippet whose text is about blocking, such as a note that explains "429 Too many requests", can be read as a block page, even with a status of 200: check the verdict against what you converted.

`signals.refetch` is true for `empty`, `js_shell`, `challenge`, `access_denied` and `rate_limited`: pages whose content another fetch can return (for example through the Oxylabs Web API, with JavaScript rendering or from another country). Error pages are never fetched again: the server already said the page is not there.

Binary data is not converted at all: it is the error `binary_input`, in every language and on the command line, and the MCP tools return it as an error. Input is binary data when it starts as a compressed file, an archive, an image or a PDF does (gzip, zstd, xz, bzip2, zip, 7z, PDF, PNG, JPEG, GIF or WebP), or when, in the first 8,192 bytes of its text (as UTF-8, once decoded) or in all of it, at least 16 characters, and at least 1 in 100 of its bytes, are control characters other than tab, line feed, form feed and carriage return, of at least 8 different values. A page saved still compressed (`curl` without `--compressed`) is the usual case: decompress it, or save it again with `curl --compressed`.

The Markdown is returned whatever the verdict: a blocked page is converted as what it is.

## Reasons

`signals.reasons` lists the evidence, each with a `code` and a `detail`:

| Code | Meaning |
|---|---|
| `<verdict>_title` | The title contains a phrase of that kind, for example `challenge_title` |
| `<verdict>_text` | The visible text contains one |
| `<verdict>_noscript` | The text of a `<noscript>` contains one |
| `<verdict>_source` | A script or frame source contains one |
| `<verdict>_form` | A form's action contains one |
| `<verdict>_markup` | An element's `id` or `class` contains one |
| `js_shell_container` | The app's root element is empty |
| `http_status` | The status you passed, or the fetched page's (not given for `thin` and `empty`) |
| `script_count` | How many scripts an app shell has |
| `visible_text_chars` | How many characters of visible text the page has; always last |

## Warnings

Each warning has a `code`, a `message` for people, and a `count`. "Shown" warnings are the ones the command line prints and the MCP server reports, because you can act on them or they explain missing or cut output; the others stay in the result.

| Code | Shown | Meaning |
|---|---|---|
| `input_not_html` | yes | The input has no HTML tags, so it was converted as text |
| `frameset_ignored` | yes | The page is a frameset; the pages of its frames were not fetched |
| `invalid_bytes_replaced` | yes | Byte input had sequences that are invalid in its encoding; each became U+FFFD |
| `relative_urls_unresolved` | yes | Relative URLs were kept as written: pass the page's URL to make them absolute. With a base URL, it means the page has so many relative URLs that making them all absolute would have made the output far larger than the page, so the rest stay as written |
| `node_limit_reached` | yes | The page makes more elements, or more attribute text, than the limits allow for its size, so the rest of it was left out |
| `content_unusable` | yes | The HTML is not the page's content (see the verdicts above) |
| `no_main_content` | yes | `llm` mode kept nothing of a page with text, because all of it is in menus, page headers and footers or other parts it leaves out (verdicts `ok` and `thin`). `full` mode keeps them |
| `truncated` | yes | The `llm` output was cut to fit `max_tokens` |
| `max_tokens_ignored` | yes | `max_tokens` was set in `full` mode, which never cuts its output |
| `fallback_not_configured` | yes | The page was not fetched again: refetching is on but no Oxylabs Web API key is set, or, on the command line only, refetching is off. The message says which, and what to do |
| `fallback_no_url` | yes | The page was not fetched again: its URL is unknown |
| `fetched_via_oxylabs` | yes | The page was fetched through the Oxylabs Web API (paid requests were made) |
| `fallback_failed` | yes | Fetching the page through the Oxylabs Web API failed; the result is of the given HTML |
| `depth_limit_flattened` | no | Content nested deeper than `max_depth`, or lists, quotes or definition lists nested deeper than 32 levels, was flattened into its deepest kept level |
| `unsafe_url_removed` | no | A link or image with a scheme such as `javascript:` was replaced by its text |
| `nested_link_flattened` | no | A link inside another link was reduced to its text |
| `data_uri_omitted` | no | An image with a `data:` source was replaced by its alt text |
| `list_number_out_of_range` | no | An ordered list had a number CommonMark cannot write, so it was written unordered |
| `table_simplified` | no | A table with merged cells, a table inside, code of several lines in a cell, or rows a pipe table would pad with thousands of empty cells, was written as HTML |
| `json_ld_invalid` | no | A JSON-LD block was not valid JSON, so the metadata leaves it out |
| `extraction_fallback` | no | `llm` mode could not tell the main content apart, so it kept the whole page without its boilerplate |
