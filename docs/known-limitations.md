# Known limitations

What the converter does not do, found on real pages. Figures for real pages were measured on 6,000 real test pages.

## Both modes

- **Style sheets are not evaluated.**
  - Text set apart only by a style sheet runs together when the sheet is linked from another file. A class rule in the page's own `<style>` that shows an element as a block (`.name { display: block }`) keeps its text apart from text that touches it on the same line. The element's own `style` attribute makes it a block.
  - In a code block, lines made only by elements that a class rule shows as blocks run together; real code blocks make their lines with newlines, `<br>` or block elements, which are kept.
  - Content hidden only by CSS classes stays, such as mega-menus shown on hover.
  - Inline `display: none`, inline `visibility: hidden`, the `hidden` attribute and a closed `<dialog>` (without `open`, such as a help or sign-in window) are honored in both modes, except on what a reader can open: a tab panel, what an `aria-controls` names, and text right after its `<summary>`, or after its button when the button has `aria-expanded` (closed answers, more tabs). Menus, forms and what a button with `aria-haspopup` opens stay out too, unless an `aria-controls` names them: then `full` mode keeps them, and `llm` mode leaves out what it takes for a menu or a form. An element hidden by its own style that holds nearly all the page's text (more than 90%, as text rather than links or a form) is shown: pages that a script shows once loaded hide their content this way.
- **Scripts are not run.** Content that only JavaScript creates is missing. Such pages are detected as `js_shell`, and refetching with JavaScript rendering can get them. Three script patterns are replayed without running scripts:
  - React's streamed segments (`<div hidden id="S:…">`), moved to their boundary;
  - images and content whose only copy is in a `<noscript>` right after an empty placeholder;
  - on pages that show almost nothing, content in `<noscript>` for visitors without JavaScript.
- **Layout tables become text, cell by cell.** These count as layout: tables holding tables without header cells or a caption, `border="0"`/`cellpadding="0"`/`cellspacing="0"` without header cells or a caption, one-cell tables, and one-column tables of blocks. A row's cells are not joined on one line (such as a rank and its title in a numbered list of links). A layout table that only holds one table in parts is written as that one table.
- **Tables with merged cells, tables inside or code of several lines in a cell are HTML.** Pipe tables cannot show `colspan`, `rowspan`, a table in a cell or the lines of a code block, so such tables stay cleaned HTML in both modes, keeping only the spans; the code is a `<pre>` in its cell. HTML tables cost more tokens.
  - An empty cell spanning columns only spaces the table: it becomes that many empty cells, and empty rows go unless a span crosses them.
  - A table that a pipe table would pad with more than 10,000 empty cells, more than its own, is HTML too. The real test pages pad at most 1,023.
- **Code written as lines without `<pre>` is one line.** A `<code>` element whose lines are made with `<br>` or blocks, with no `<pre>` inside it, becomes one code span, its lines joined by spaces. A `<code>` element whose own `style` keeps line breaks (`white-space: pre`, `pre-wrap`, `pre-line` or `break-spaces`) is a code block when it has lines. Other text kept in lines only by such a style becomes one line.
- **Input is read as HTML, also when it is plain text or Markdown.** As in a browser, its line breaks join lines into one paragraph, Markdown marks are escaped as text, and text that looks like a tag (`<note>`) is dropped. The `input_not_html` warning comes only when the input has no tag at all.
- **Very long lines stay long.** A paragraph or a run of inline links is one line, however long. Touching links are separated by a space, except a raised or lowered footnote link.
- **Absolute link URLs are kept as written; relative ones made absolute are not.** An absolute URL keeps its non-ASCII letters, unless it has a space, a control character, `<`, `>` or `\`. Such a URL, and every relative URL made absolute with the page's URL, is written as the URL Standard serializes it: non-ASCII letters and some punctuation, such as `^` in the path, are percent-encoded (`/naïve` becomes `https://example.com/na%C3%AFve`, `tel:32 27 22 00` becomes `tel:32%2027%2022%2000`). Hosts are never converted to Punycode.

## `llm` mode

`llm` mode finds the main content from the page's structure and text, as reader views do. Where that is unclear, it can keep too much or too little:

- **Store fronts, listings and section fronts** are mostly links, like navigation. `llm` mode keeps the items on most such pages, but can drop items that are little more than bare links. `full` mode keeps them all.
- **Short link blocks inside the content**, such as an author list made of links, can be taken for navigation.
- **Reviews and comments** are dropped when the rest of the page outweighs them, including product reviews marked as comments. On forums and Q&A pages, where the posts are the content, they stay.
- **A long table next to shorter text**, such as a patent's citations, can be chosen as the main content instead of the text.
- **Text marked `aria-hidden="true"`** is dropped even when it is the only visible copy, such as a headline written only in a link stretched over a card. What the reader can turn to stays: the other slides of a carousel, and closed answers and tabs, when the page's markup shows that they are (like siblings with one marked as active, `aria-roledescription`, a tab panel, a `<summary>`, or a button with `aria-controls` or `aria-expanded`). An answer that nothing but a class name or a script ties to its question is still dropped.
- **What a style sheet hides by id is dropped** (`#panel { display: none }`), when no other rule can show it and it holds less than half of the page's text, even if a script would show it. `full` mode keeps it.
- **No description is made up.** The metadata has a description only when the page declares one (`<meta name="description">`, Open Graph, Twitter or JSON-LD).

## Limits that stop malicious input

The real test pages stay far below each of these limits. They stop a page made to exhaust time or memory.

- **Two patterns are slow in the HTML parser**, with time growing with the square of their length (times on an Apple M1):
  - a tag with a huge number of distinct attributes (about 7 seconds for 1.2 MB on one tag; the most on a real test page is 7,617 attributes);
  - unclosed links repeated with formatting and block elements around them (`<h2><b><div><a>` over and over; about 8 seconds for 600 KB).

  A service that converts untrusted HTML should limit each conversion's time, as `htm mcp` does (30 seconds, after which the conversion stops), or lower `max_input_bytes`. The library and the language packages cannot stop a conversion once it has started (a timeout around a call, an async one included, stops only the waiting), so a service that needs a hard time limit should convert untrusted pages in a separate process.
- **Memory depends on the markup.** Real test pages of 256 KiB or more took at most 23 times their size, and 14 times from 1 MiB up. The largest, 15 MiB, took 150 MiB, and a 74 MiB page over the default limit took 475 MB. Smaller pages take more for their size, for fixed costs. The worst page measured that was crafted to make as many elements as the node limit allows took about 81 times its size, about 2.7 GB at 32 MiB, so convert several large untrusted pages at once with care, or lower `max_input_bytes`.
- **A page is built up to a node and an attribute limit**, with a `node_limit_reached` warning: 21 elements for every 100 bytes of input plus 50,000, and attribute text of four times the input plus 1 MiB. The real test pages make at most 7 elements per 100 bytes, and about one byte of attribute text per byte of input.
- **Relative URLs are made absolute within a budget.** Each resolution costs the base URL's length; past twice the input size plus 1 MiB, the rest stay as written, with a `relative_urls_unresolved` warning. The real test pages use at most a fifth of it.
- **Many large ragged tables can make the Markdown about 22 times the input.** Each stays a pipe table, and the output still grows in step with the input.
- **Indentation stops at 64 columns.** Deeper list or quote levels are written at 64 columns and read as part of the level above. The real test pages indent at most 49 columns.
- **JSON-LD is kept up to 64 levels deep.** Deeper blocks are left out of the metadata with a `json_ld_invalid` warning. The real test pages nest at most 11 levels.

## Detection

- **CAPTCHA wording alone does not make a page `challenge`.** Normal pages mention CAPTCHAs too (classified ads, contact forms), so a page counts as a verification page only when it is short and shows more signs. They are verification wording, CAPTCHA markup or scripts, or a status such as 403 or 503. A short page that asks for a CAPTCHA only in its text can be `thin`; with its HTTP status passed, 403 makes it `access_denied` and a 5xx `error_page`, so it is still flagged as not the page's content.

## MCP server

- **On Windows, a hard link to the key file is not caught by its name.** The server never reads the file its key came from, also under another name; on Windows it does not recognize a hard link to that file. A file that holds the server's key is still refused, so the key never reaches a result.

## Pages fetched through the Oxylabs Web API

- **A page not in UTF-8 needs its encoding declared.** The Web API returns pages as UTF-8 text, writing each byte that is not UTF-8 as `\xNN`. The converter restores the bytes of a page it fetched when the page declares its encoding in its first 1,024 bytes (a `charset=` in a `<meta>` tag, or an XML declaration), or when the `charset` option names one: `--charset` on the command line, `Options::with_charset` in Rust, `charset` in Python and Node.js when they refetch a page (their `convert_url` and `convertUrl` take none), and `charset` in the Go, .NET, Java, Ruby and PHP packages (Ruby's `convert_url` and the MCP server take none). A page that names its encoding only in the HTTP header keeps the `\xNN` text, and so does a saved copy that already holds it.
- **UTF-16 needs a byte order mark.** As in a browser, a page in UTF-16 without one (or without an XML declaration) is read as a one-byte encoding: its text comes out garbled, or it is refused as `binary_input`. Give its encoding: `--charset utf-16le` (or `utf-16be`), or the `charset` option.
