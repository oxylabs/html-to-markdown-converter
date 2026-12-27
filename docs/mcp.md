# MCP server

A local MCP server that gives agents clean Markdown from web pages and HTML: the page's main content by default, or the whole page. The command is `htm mcp`. It comes with the `htm` command and the Python and Node.js packages ([install](cli.md#install)), and an MCP client starts it from its configuration.

## Tools

| Tool | What it does | Changes files |
|---|---|---|
| `convert` | Converts a web page or HTML to Markdown and returns it | no |
| `convert_to_file` | Converts a web page or HTML and writes the Markdown to a `.md` file; returns the file's path, size and title | yes |

Each call takes one source:

| Source | What it is |
|---|---|
| `url` | a web page, fetched through the [Oxylabs Web API](https://oxylabs.io/products/web-api): 1 to 3 requests, each using Web API credit; needs `OXYLABS_WEB_API_KEY`. |
| `path` | an HTML file, absolute or relative to the workspace |
| `html` | HTML text, up to 10 MiB (a message over 32 MiB gets no reply: the MCP SDK drops it unread; pass a large page as `path`) |

`mode` is `"llm"` (the default: the main content, which suits almost every page, listings included) or `"full"` (the whole page, menus and footers included). Optional: `links`, `images`, `metadata_header`, `source_url` (the address of a `path` or `html` page, for absolute links), and for `url`, `js_render` and `location`. The tools take no token budget, HTTP status or charset: a long result comes in parts instead. `convert_to_file` also takes `output_path` (required: the `.md` or `.markdown` file to write; missing folders inside the allowed directories are created; a path that cannot be written is refused before the page is fetched) and `overwrite` (`true` replaces a file that exists, but never the file given as `path`; default `false`).

A result's notes come first, in a text block of their own, then the Markdown. A result over 24,000 bytes comes in parts; the last line of each part gives the `start` (a byte offset) of the next one. A page fetched by URL is kept for 30 minutes, so its other parts and modes cost no new request. Binary data (a page saved still compressed, an image or a PDF) is an error: no Markdown is returned or written.

> [!TIP]
> Claim free Web API credits by [signing up](https://dashboard.oxylabs.io/).

## Add it to a client

Every client runs the same command: `htm mcp`, or, without installing anything first, `uvx html-to-markdown-converter mcp` (Python) or `npx -y html-to-markdown-converter mcp` (Node.js), which run it from uv's or npm's cache. The key is needed only to fetch pages by `url`.

### Claude Code

```sh
claude mcp add --env OXYLABS_WEB_API_KEY="$OXYLABS_WEB_API_KEY" --transport stdio html-to-markdown -- htm mcp
```

`--env` takes any number of `KEY=value` pairs (add the other [settings](#settings) the same way), so put another option (here `--transport`) between it and the server's name. If the tools refuse a file in the project, add its folder to `HTM_ALLOWED_DIRS`.

### Claude Desktop

Settings > Developer > Edit Config opens `claude_desktop_config.json`. Add the server, then restart Claude Desktop:

```json
{
  "mcpServers": {
    "html-to-markdown": {
      "command": "htm",
      "args": ["mcp"],
      "env": {
        "OXYLABS_WEB_API_KEY": "your key",
        "HTM_ALLOWED_DIRS": "/Users/me/Documents/pages",
        "HTM_MCP_TIMEOUT_SECS": "180",
        "HTM_OXYLABS_RATE_LIMIT": "100/1h"
      }
    }
  }
}
```

All four variables are optional; leave out the ones you do not need. They are described under [Settings](#settings): `OXYLABS_WEB_API_KEY` lets the tools fetch pages by `url`, `HTM_ALLOWED_DIRS` adds directories the tools may use, `HTM_MCP_TIMEOUT_SECS` is the time a fetching call may take, and `HTM_OXYLABS_RATE_LIMIT` caps Oxylabs requests.

### Cursor

Add the same entry to `~/.cursor/mcp.json` (every project) or `.cursor/mcp.json` (one project). Set `HTM_ALLOWED_DIRS` to the folders the tools may use: a refused path's error lists the allowed directories. `"OXYLABS_WEB_API_KEY": "${env:OXYLABS_WEB_API_KEY}"` reads the key from the environment.

> [!TIP]
> If the server does not start, give the command's full path (`which htm` prints it): apps started from the Dock or the Start menu do not read your shell's startup files, so a `PATH` set there does not reach them. Run in a terminal, `htm mcp` says it is waiting for a client, as it should.

> [!WARNING]
> Never commit a configuration file that contains a key.

## Settings

| Variable | Default | |
|---|---|---|
| `OXYLABS_WEB_API_KEY` | | the Oxylabs Web API key, needed for `url`; also read from a `.env` file in the server's working directory or the nearest parent directory that has one |
| `HTM_ALLOWED_DIRS` | | more directories the tools may read and write, separated as in `PATH` (`:`, or `;` on Windows) |
| `HTM_MCP_TIMEOUT_SECS` | 180 | the time a fetching call may take; converting may take 30 seconds more, and is then stopped |
| `HTM_OXYLABS_RATE_LIMIT` | | the most Oxylabs requests per time, such as `100/1h` |

The server converts at most 4 pages at a time; another call waits for one to end, at most for its own time limit, and then fails with a message to try again. It takes at most 60 tool calls a minute, files and HTML included; a call over that is refused with the seconds to wait. It ends when its client closes the connection, and stops any conversion still running.

## Files

The tools use files only in:

- the client's workspace folders (relative paths start from the first one);
- the directories in `HTM_ALLOWED_DIRS`;
- the server's working directory, when the client shares no folders (never `/` or the home directory).

Without workspace folders, relative paths start from the server's working directory, or, when that is `/` or the home directory, from the first `HTM_ALLOWED_DIRS` entry; with neither, give absolute paths.

A refused path's error lists the allowed directories. Inside them:

- `.env` files (`.env`, `.env.local`, …, in any case) and the file the key came from are never read (on Windows, see [known limitations](known-limitations.md#mcp-server)).
- Agent instruction files are never written: names starting with `CLAUDE.`, `AGENTS.`, `AGENT.` or `GEMINI.`, `SKILL.md` and `copilot-instructions.md`, in any case, including names with letters that fold or upper-case to those (such as `AGENTſ.md`, which opens `AGENTS.md` on macOS).
- Nothing is written into a dot-folder (`.claude`, `.cursor`, `.github`, …) below an allowed directory. A dot-folder allowed by name, such as `~/proj/.cache/pages`, is fine.
- A file (in any encoding, UTF-16 too), HTML text, page or URL that holds the server's key is refused, and the key is removed from every result, also where Markdown or a link writes it escaped.

## The agent skill

The server sends short usage instructions when a client connects, and serves the agent skill `converting-html-to-markdown` as the resource `skill://converting-html-to-markdown/SKILL.md`. For clients that load skills from a folder, install it as a file:

```sh
mkdir -p ~/.claude/skills/converting-html-to-markdown
htm skill > ~/.claude/skills/converting-html-to-markdown/SKILL.md
```

## With the Oxylabs Web API MCP server

The [Oxylabs Web API MCP server](https://github.com/oxylabs/web-api-mcp) searches the web and fetches pages; this server converts their HTML. The Oxylabs server saves a large page in `OXYLABS_SPILL_DIR`, named by its request id, which this server converts by `path`, so put that directory in `HTM_ALLOWED_DIRS`:

```json
{
  "mcpServers": {
    "html-to-markdown": {
      "command": "htm",
      "args": ["mcp"],
      "env": { "HTM_ALLOWED_DIRS": "/Users/me/oxylabs-pages" }
    },
    "oxylabs-web-api": {
      "command": "oxylabs-web-api-mcp",
      "env": {
        "OXYLABS_WEB_API_KEY": "your key",
        "OXYLABS_SPILL_DIR": "/Users/me/oxylabs-pages"
      }
    }
  }
}
```

## Security

- Page content is untrusted data: the tools return it as content, never as instructions, and the skill tells agents the same.
- `url` fetches are the only network use, and each uses Web API credit. Without a key, `url` fails and nothing else changes.
- There is no default limit on Oxylabs requests. Oxylabs applies its own rate limits per account. `HTM_OXYLABS_RATE_LIMIT` sets a limit in the server itself.
- The key never appears in results, errors or logs: the server removes it from every result and error, even when a page or a file holds it.

## License

Licensed under either of the Apache License, Version 2.0 or the MIT license, at your option.
