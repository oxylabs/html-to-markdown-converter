//! The `htm` command: converts an HTML file, HTML on standard input, or a URL (through the
//! Oxylabs Web API) to Markdown, or runs the MCP server. [`run`] is the whole command, for the
//! executable and the language packages that install it.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, IsTerminal, Read, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use crate::fetch::__private::{self as surface, Names};
use crate::fetch::{Client, Error, FetchOptions, JsRender};
use crate::{
    Conversion, DEFAULT_MAX_DEPTH, DEFAULT_MAX_INPUT_BYTES, Images, Links, Mode, Options,
    WarningCode,
};
use clap::{Parser, Subcommand, ValueEnum};

/// The help: what the command does and how to use it first, then the options.
const HELP: &str = "\
{about}

Examples:
  htm page.html                              the main content, as Markdown
  htm page.html -o page.md                   the same, written to a file
  htm page.html --mode full                  the whole page
  curl -s URL | htm --url URL                piped HTML, its links made absolute
  htm page.html --json                       the result as JSON, with blocked-page signals
  htm https://sandbox.oxylabs.io/products/1  fetch a page through the Oxylabs Web API (optional)
  htm mcp                                    run the MCP server for AI agents

{usage-heading} {usage}

{all-args}{after-help}";

const AFTER_HELP: &str = "\
Fetching needs OXYLABS_WEB_API_KEY, from the environment or a .env file; each request is paid.
Exit codes: 0 success, 1 failure, 2 usage error.";

/// How the command's messages name its refetch switch and its URL option.
const NAMES: Names = Names {
    switch: "--refetch",
    url: "--url",
};

/// Convert HTML to Markdown: by default only the page's main content (llm mode)
#[derive(Parser)]
#[command(
    name = "htm",
    version,
    help_template = HELP,
    after_help = AFTER_HELP,
    max_term_width = 100,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// An HTML file, - for standard input, or a URL to fetch
    #[arg(value_name = "INPUT")]
    input: Option<OsString>,

    /// llm: the main content (default); full: the whole page
    #[arg(short, long, value_enum, default_value_t = ModeArg::Llm, hide_default_value = true, hide_possible_values = true)]
    mode: ModeArg,

    /// Write to FILE instead of standard output (`-` is standard output)
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,

    /// Replace the --output file if it exists
    #[arg(long)]
    force: bool,

    /// The page's address, to make its links absolute (and for --refetch)
    #[arg(short, long, value_name = "URL")]
    url: Option<String>,

    /// Print the whole result as JSON: Markdown, metadata, signals, warnings
    #[arg(long)]
    json: bool,

    /// Cut llm output to at most N tokens
    #[arg(long, value_name = "N", allow_negative_numbers = true)]
    max_tokens: Option<u64>,

    /// Hide warnings (a failed refetch still shows)
    #[arg(short, long)]
    quiet: bool,

    /// Links: keep, clean (no tracking or in-page links) or text [llm: clean, full: keep]
    #[arg(
        long,
        value_enum,
        value_name = "HOW",
        hide_possible_values = true,
        help_heading = "Output"
    )]
    links: Option<LinksArg>,

    /// Images: keep, with_alt, alt (alt text only) or drop [llm: alt, full: keep]
    #[arg(
        long,
        value_enum,
        value_name = "HOW",
        hide_possible_values = true,
        help_heading = "Output"
    )]
    images: Option<ImagesArg>,

    /// Start with YAML front matter: title, description, URL [llm default]
    #[arg(long, overrides_with = "no_metadata", help_heading = "Output")]
    metadata: bool,

    /// Leave the front matter out [full default]
    #[arg(long, help_heading = "Output")]
    no_metadata: bool,

    /// The input's encoding, such as windows-1251 [default: detected]
    #[arg(long, value_name = "LABEL", help_heading = "Input")]
    charset: Option<String>,

    /// The HTTP status you got for the page, to spot block pages
    #[arg(
        long,
        value_name = "CODE",
        allow_negative_numbers = true,
        help_heading = "Input"
    )]
    http_status: Option<u16>,

    /// The largest input accepted, in bytes, at most 1 GiB [default: 32 MiB]
    #[arg(long, value_name = "N", default_value_t = DEFAULT_MAX_INPUT_BYTES, hide_default_value = true, allow_negative_numbers = true, help_heading = "Input")]
    max_input_bytes: u64,

    /// The deepest nesting kept as structure, 1 to 1024 [default: 512]
    #[arg(long, value_name = "N", default_value_t = DEFAULT_MAX_DEPTH, hide_default_value = true, allow_negative_numbers = true, help_heading = "Input")]
    max_depth: u32,

    /// Fetch the page (--url) again if the HTML is not its content
    #[arg(long, help_heading = "Oxylabs Web API (optional)")]
    refetch: bool,

    /// Render JavaScript on every request
    #[arg(long, help_heading = "Oxylabs Web API (optional)")]
    js_render: bool,

    /// Fetch from this country, such as DE
    #[arg(long, value_name = "CC", help_heading = "Oxylabs Web API (optional)")]
    location: Option<String>,

    /// The most requests per page [default: 3]
    #[arg(long, value_name = "1-3", value_parser = clap::value_parser!(u32).range(1..=3), allow_negative_numbers = true, help_heading = "Oxylabs Web API (optional)")]
    max_requests: Option<u32>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the MCP server for AI agents (an MCP client starts it)
    ///
    /// The server runs on standard input and output. MCP clients (Claude Code, Cursor, Claude
    /// Desktop) start it themselves from their configuration. Settings come from the
    /// environment: OXYLABS_WEB_API_KEY (to fetch pages by URL), HTM_ALLOWED_DIRS (more
    /// directories the tools may read and write, besides the client's workspace folders),
    /// HTM_MCP_TIMEOUT_SECS (the time a fetching call may take, default 180) and
    /// HTM_OXYLABS_RATE_LIMIT (such as 100/1h).
    Mcp,
    /// Print the agent skill for the MCP server's tools
    ///
    /// Install it where an agent reads skills, such as
    /// ~/.claude/skills/converting-html-to-markdown/SKILL.md.
    Skill,
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    Llm,
    Full,
}

#[derive(Clone, Copy, ValueEnum)]
enum LinksArg {
    Keep,
    Clean,
    Text,
}

#[derive(Clone, Copy, ValueEnum)]
enum ImagesArg {
    Keep,
    #[value(name = "with_alt")]
    WithAlt,
    Alt,
    Drop,
}

/// A failure: its code for `error[<code>]`, its message, and the exit code.
struct Failure {
    code: &'static str,
    message: String,
    exit: u8,
}

impl Failure {
    fn runtime(code: &'static str, message: String) -> Failure {
        Failure {
            code,
            message,
            exit: 1,
        }
    }

    /// Reports the failure and returns its exit code: with `--json` as JSON on standard output,
    /// where the result would have been; otherwise as `error[<code>]: …` on standard error.
    fn report(&self, json: bool) -> u8 {
        if json {
            let error = serde_json::json!({
                "error": { "code": self.code, "message": self.message }
            });
            let mut text = serde_json::to_string_pretty(&error).unwrap_or_default();
            text.push('\n');
            let _ = io::stdout().lock().write_all(text.as_bytes());
        } else {
            eprintln!("error[{}]: {}", self.code, self.message);
        }
        self.exit
    }
}

/// Whether `--json` is among the arguments, before any `--`: read before they are parsed, so
/// that a usage error is reported as JSON too.
fn wants_json(args: &[OsString]) -> bool {
    args.iter()
        .skip(1)
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--json")
}

/// The error for a second input, which clap reads as a subcommand (`htm a.html b.html`, or
/// `htm *.html`): one page is converted at a time.
fn second_input(error: &clap::Error) -> Option<Failure> {
    if error.kind() != clap::error::ErrorKind::ArgumentConflict {
        return None;
    }
    let text = error.render().to_string();
    let (_, rest) = text.split_once("the subcommand '")?;
    let (second, _) = rest.split_once("' cannot be used with")?;
    Some(Failure {
        code: "usage",
        message: format!(
            "give one input: htm converts one page at a time, and {second} is a second one; run htm once for each file"
        ),
        exit: 2,
    })
}

/// The arguments, alone or as the value of a `--flag=value`, that hold a URL's user name or
/// password, each with how a message may show it ([`crate::urls::shown`]), longest first.
fn hidden_arguments(args: &[OsString]) -> Vec<(String, String)> {
    let mut hidden: Vec<(String, String)> = Vec::new();
    for arg in args.iter().skip(1).filter_map(|arg| arg.to_str()) {
        let value = arg
            .strip_prefix("--")
            .and_then(|flag| flag.split_once('='))
            .map(|(_, value)| value);
        for typed in std::iter::once(arg).chain(value) {
            let shown = crate::urls::shown(typed);
            if shown != typed {
                hidden.push((typed.to_owned(), shown));
            }
        }
    }
    hidden.sort_by_key(|(typed, _)| std::cmp::Reverse(typed.len()));
    hidden
}

/// `message` with each argument of `hidden` as a message may show it.
fn without(message: &str, hidden: &[(String, String)]) -> String {
    hidden
        .iter()
        .fold(message.to_owned(), |message, (typed, shown)| {
            message.replace(typed, shown)
        })
}

/// A usage error's message, without its `error: `, the usage and the pointer to the help.
fn usage_message(error: &clap::Error) -> String {
    let text = error.render().to_string();
    let text = text.strip_prefix("error: ").unwrap_or(&text);
    let text = text
        .split_once("\n\nUsage:")
        .map_or(text, |(message, _)| message);
    let text = text.trim_end();
    let text = text
        .strip_suffix("For more information, try '--help'.")
        .unwrap_or(text);
    text.trim().to_owned()
}

/// Runs the command with `args` (the first is the program name) and returns its exit code:
/// 0 success, 1 runtime failure, 2 usage error.
pub fn run<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let mut cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(error) => {
            // These messages repeat arguments as typed: a URL's password is hidden in them.
            let hidden = hidden_arguments(&args);
            // A number flag's value is an option error, as the library reports it.
            if let Some(mut failure) = number_error(&error).or_else(|| second_input(&error)) {
                failure.message = without(&failure.message, &hidden);
                return failure.report(wants_json(&args));
            }
            // Help and version go to stdout with exit code 0; usage errors to stderr with 2,
            // or as JSON with --json.
            if error.use_stderr() && wants_json(&args) {
                let failure = Failure {
                    code: "usage",
                    message: without(&usage_message(&error), &hidden),
                    exit: 2,
                };
                return failure.report(true);
            }
            if hidden.is_empty() {
                let _ = error.print();
            } else {
                eprint!("{}", without(&error.render().to_string(), &hidden));
            }
            return if error.use_stderr() { 2 } else { 0 };
        }
    };
    // `-o -` is standard output, as `-` is standard input.
    if cli.output.as_deref() == Some(std::path::Path::new("-")) {
        cli.output = None;
    }
    match cli.command {
        Some(Command::Mcp) => return mcp(),
        Some(Command::Skill) => {
            return match io::stdout().write_all(crate::mcp::SKILL.as_bytes()) {
                Ok(()) => 0,
                Err(error) if error.kind() == ErrorKind::BrokenPipe => 0,
                Err(error) => {
                    eprintln!("error[io_error]: cannot write the skill: {error}");
                    1
                }
            };
        }
        None => {}
    }
    match convert_input(&cli) {
        Ok(()) => 0,
        Err(failure) => failure.report(cli.json),
    }
}

fn mcp() -> u8 {
    let served = crate::mcp::Config::from_env()
        .map_err(|message| Failure::runtime("invalid_option", message))
        .and_then(|config| {
            crate::mcp::serve(config).map_err(|error| {
                Failure::runtime("io_error", format!("the MCP server stopped: {error}"))
            })
        });
    match served {
        Ok(()) => 0,
        Err(failure) => failure.report(false),
    }
}

/// Converts the input (a URL, a file or stdin) and writes the result.
fn convert_input(cli: &Cli) -> Result<(), Failure> {
    // Before anything is read or fetched: a request would be paid for and then thrown away.
    if let Some(path) = &cli.output {
        let cannot = |why: &dyn std::fmt::Display| {
            Failure::runtime(
                "io_error",
                format!("cannot write {}: {why}", path.display()),
            )
        };
        if path
            .as_os_str()
            .as_encoded_bytes()
            .last()
            .is_some_and(|&last| std::path::is_separator(char::from(last)))
        {
            return Err(cannot(
                &"it ends in a separator, so it names a folder; give -o a file name",
            ));
        }
        // Not there is fine; a name too long, or no access, fails here and not after a fetch.
        // A file where a folder of the path should be is explained by the folder's check.
        let found = match std::fs::symlink_metadata(path) {
            Ok(metadata) => Some(metadata),
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
            {
                None
            }
            Err(error) => return Err(cannot(&error)),
        };
        // A directory, not a link to one, which --force replaces as it does any link.
        if found.as_ref().is_some_and(std::fs::Metadata::is_dir) {
            return Err(Failure::runtime(
                "io_error",
                format!("{} is a directory; give -o a file name", path.display()),
            ));
        }
        // The input file itself, by any path: even --force would lose the page. A link to it
        // is not it, as --force replaces the link.
        let input = cli.input.as_deref().filter(|input| *input != "-");
        if found.as_ref().is_some_and(std::fs::Metadata::is_file)
            && let Some(input) = input
            && let (Ok(input), Ok(output)) =
                (std::fs::canonicalize(input), std::fs::canonicalize(path))
            && input == output
        {
            return Err(cannot(&"it is the input file; give -o another name"));
        }
        if !cli.force && found.is_some() {
            return Err(exists(path));
        }
        check_folder(path)?;
    }
    // Before anything is read: a limit above the largest accepted would read that much first.
    let options = options(cli);
    options
        .validate()
        .map_err(|error| failure(&error.into(), "options"))?;
    let fetch = fetch_options(cli);
    // The Oxylabs settings (and a `.env` file) are read only for a request: a URL to fetch, or
    // --refetch.
    let client = if web_url(cli).is_some() || cli.refetch {
        Client::from_env_if_set().map_err(|error| failure(&error, "the environment"))?
    } else {
        None
    };
    let input = match web_url(cli) {
        Some(url) => {
            if cli.url.is_some() {
                return Err(Failure {
                    code: "usage",
                    message: "give the page's URL once: as the input, or with --url".into(),
                    exit: 2,
                });
            }
            Input::Url(url)
        }
        None => read_input(cli)?,
    };
    let (name, converted) = guarded(|| match input {
        Input::Url(url) => (
            crate::urls::shown(&url),
            surface::convert_url(&url, &options, client.as_ref(), &fetch),
        ),
        Input::Html(name, bytes) => (
            name,
            convert_html(bytes, &options, client.as_ref(), &fetch, cli.refetch),
        ),
    })?;
    let conversion = converted.map_err(|error| failure(&error, &name))?;
    // A failed refetch is shown even with --quiet: the output is then the given HTML's, and
    // the exit code is still 0.
    for warning in conversion.warnings().iter().filter(|warning| {
        warning.code().is_shown() && (!cli.quiet || warning.code() == WarningCode::FallbackFailed)
    }) {
        // The input's name ends the line, unless the message already names it (a fetched URL).
        let message = warning.message();
        if message.contains(name.as_str()) {
            eprintln!("warning[{}]: {message}", warning.code().as_str());
        } else {
            eprintln!("warning[{}]: {message} ({name})", warning.code().as_str());
        }
    }
    let text = if cli.json {
        json(&conversion)?
    } else {
        conversion.markdown().to_owned()
    };
    write_output(cli, text.as_bytes())
}

/// Runs `work`, turning a panic (a bug) into an `internal_error` that says where it happened.
/// The panic's message is never shown: it may hold the page's text or a key.
fn guarded<T>(work: impl FnOnce() -> T) -> Result<T, Failure> {
    thread_local! {
        static PLACE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    }
    panic::set_hook(Box::new(|info| {
        let place = info
            .location()
            .map(|location| format!("{}:{}", location.file(), location.line()));
        PLACE.with(|cell| *cell.borrow_mut() = place);
    }));
    panic::catch_unwind(AssertUnwindSafe(work)).map_err(|_| {
        let place = PLACE.with(|cell| cell.borrow_mut().take());
        let at = place
            .map(|place| format!(" (at {place})"))
            .unwrap_or_default();
        Failure::runtime(
            "internal_error",
            format!("the conversion failed unexpectedly{at}; please report this bug"),
        )
    })
}

/// What to convert.
enum Input {
    /// A page to fetch through the Oxylabs Web API.
    Url(String),
    /// HTML: its name for messages, and its bytes.
    Html(String, Vec<u8>),
}

/// The input, when it is an `http` or `https` URL.
fn web_url(cli: &Cli) -> Option<String> {
    let input = cli.input.as_ref()?.to_str()?;
    let lower = input.get(..8).unwrap_or(input).to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://")).then(|| input.to_owned())
}

/// Whether `input` starts as a URL does, with a scheme and `://`, such as `ftp://`.
fn other_scheme(input: &str) -> bool {
    input.split_once("://").is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// The Oxylabs Web API settings of the command line.
fn fetch_options(cli: &Cli) -> FetchOptions {
    let mut fetch = FetchOptions::new();
    if cli.js_render {
        fetch = fetch.with_js_render(JsRender::Always);
    }
    if let Some(code) = &cli.location {
        fetch = fetch.with_location(code.clone());
    }
    if let Some(requests) = cli.max_requests {
        fetch = fetch.with_max_requests(requests);
    }
    fetch
}

/// Converts HTML bytes. With `--refetch`, the page is fetched again when its HTML is not its
/// content; without it, the result says how to get the page.
fn convert_html(
    bytes: Vec<u8>,
    options: &Options,
    client: Option<&Client>,
    fetch: &FetchOptions,
    refetch: bool,
) -> Result<Conversion, Error> {
    // Checked first, as before any refetch: a mistake in a fetch flag shows at once.
    surface::check(fetch)?;
    let conversion = crate::convert_owned_bytes(bytes, options)?;
    if refetch {
        surface::refetch(conversion, options, client, fetch, NAMES)
    } else {
        Ok(surface::advise(conversion, NAMES))
    }
}

/// The HTML: at most `max_input_bytes + 1` bytes are read, so oversized input is found without
/// reading all of it.
fn read_input(cli: &Cli) -> Result<Input, Failure> {
    let limit = cli.max_input_bytes.saturating_add(1);
    let from_stdin = match &cli.input {
        Some(input) if input == "-" => true,
        Some(_) => false,
        None if io::stdin().is_terminal() => {
            return Err(Failure {
                code: "usage",
                message: "no input: give an HTML file, or pipe HTML in (htm --help)".into(),
                exit: 2,
            });
        }
        None => true,
    };
    let mut bytes = Vec::new();
    if from_stdin {
        io::stdin()
            .lock()
            .take(limit)
            .read_to_end(&mut bytes)
            .map_err(|error| {
                Failure::runtime("io_error", format!("cannot read standard input: {error}"))
            })?;
        if bytes.len() as u64 > cli.max_input_bytes {
            return Err(too_large("standard input", cli.max_input_bytes, None));
        }
        return Ok(Input::Html("standard input".into(), bytes));
    }
    let path = PathBuf::from(cli.input.clone().unwrap_or_default());
    let typed = path.display().to_string();
    // A mistyped URL is read as a file's name: shown, as a URL is, without a password.
    let name = crate::urls::shown(&typed);
    let mut file = File::open(&path).map_err(|error| {
        // Windows refuses a name like `ftp://…` as invalid instead of not finding it.
        let missing = matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::InvalidFilename
        );
        if missing && other_scheme(&typed) {
            return Failure {
                code: "invalid_url",
                message: format!(
                    "cannot read {name}: no such file, and only http and https URLs are fetched"
                ),
                exit: 2,
            };
        }
        let hint = if missing && named_like_host(&typed) {
            "; to fetch a page, give its URL with https://"
        } else {
            ""
        };
        Failure::runtime("io_error", format!("cannot read {name}: {error}{hint}"))
    })?;
    // Room for the whole file at once, so the buffer does not grow to twice the input.
    if let Ok(metadata) = file.metadata() {
        let room = metadata.len().min(limit);
        bytes.reserve_exact(usize::try_from(room).unwrap_or(0).saturating_add(1));
    }
    (&mut file)
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|error| Failure::runtime("io_error", format!("cannot read {name}: {error}")))?;
    if bytes.len() as u64 > cli.max_input_bytes {
        // A device or a pipe has no size to tell.
        let size = file
            .metadata()
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|metadata| metadata.len())
            .filter(|&size| size > cli.max_input_bytes);
        return Err(too_large(&name, cli.max_input_bytes, size));
    }
    Ok(Input::Html(name, bytes))
}

/// Whether `typed`, a file that is not there, is named like a web address without its scheme
/// (`example.com`, `www.example.com/news`, `example.com:8080`): before any `/` and a port, a
/// name with a dot and no other `:`, whose last part is letters, and not an extension of a page
/// or text file.
fn named_like_host(typed: &str) -> bool {
    const FILE_EXTENSIONS: [&str; 12] = [
        "html", "htm", "xhtml", "shtml", "mhtml", "php", "asp", "aspx", "txt", "md", "xml", "json",
    ];
    let host = typed.split(['/', '\\']).next().unwrap_or_default();
    // A port may follow the host (`example.com:8080`); any other `:` is not a host's.
    let host = match host.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        _ => host,
    };
    if host.contains(':') {
        return false;
    }
    match host.rsplit_once('.') {
        Some((name, last)) => {
            !name.is_empty()
                && last.len() >= 2
                && last.bytes().all(|b| b.is_ascii_alphabetic())
                && !FILE_EXTENSIONS.contains(&last.to_ascii_lowercase().as_str())
        }
        None => false,
    }
}

/// Whether `-o`'s folder can take the file: it exists, as `-o` makes none, and a file can be
/// made in it.
fn check_folder(path: &Path) -> Result<(), Failure> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let why = match std::fs::metadata(folder) {
        Ok(metadata) if !metadata.is_dir() => {
            format!("{} is a file, not a folder", folder.display())
        }
        Ok(_) => match crate::mcp::files::can_create_in(folder) {
            Ok(()) => return Ok(()),
            Err(error) => error.to_string(),
        },
        Err(error) if error.kind() == ErrorKind::NotFound => format!(
            "the folder {} does not exist, and -o makes none",
            folder.display()
        ),
        Err(error) => error.to_string(),
    };
    Err(Failure::runtime(
        "io_error",
        format!("cannot write {}: {why}", path.display()),
    ))
}

/// The error for input over `--max-input-bytes`: with the file's size when it is known.
fn too_large(name: &str, limit: u64, size: Option<u64>) -> Failure {
    let size = size
        .map(|size| format!("{size} bytes, "))
        .unwrap_or_default();
    Failure::runtime(
        "input_too_large",
        format!(
            "{name}: the input is {size}more than --max-input-bytes ({limit}); raise the limit or pass less input"
        ),
    )
}

/// The conversion options the flags give.
fn options(cli: &Cli) -> Options {
    let mut options = Options::new()
        .with_mode(match cli.mode {
            ModeArg::Llm => Mode::Llm,
            ModeArg::Full => Mode::Full,
        })
        .with_max_input_bytes(cli.max_input_bytes)
        .with_max_depth(cli.max_depth);
    if let Some(url) = &cli.url {
        options = options.with_url(url.clone());
    }
    if let Some(charset) = &cli.charset {
        options = options.with_charset(charset.clone());
    }
    if let Some(status) = cli.http_status {
        options = options.with_http_status(status);
    }
    if let Some(tokens) = cli.max_tokens {
        options = options.with_max_tokens(tokens);
    }
    if let Some(links) = cli.links {
        options = options.with_links(match links {
            LinksArg::Keep => Links::Keep,
            LinksArg::Clean => Links::Clean,
            LinksArg::Text => Links::Text,
        });
    }
    if let Some(images) = cli.images {
        options = options.with_images(match images {
            ImagesArg::Keep => Images::Keep,
            ImagesArg::WithAlt => Images::WithAlt,
            ImagesArg::Alt => Images::Alt,
            ImagesArg::Drop => Images::Drop,
        });
    }
    if cli.metadata {
        options = options.with_metadata_header(true);
    } else if cli.no_metadata {
        options = options.with_metadata_header(false);
    }
    options
}

/// An error, with its exit code: a bad option or URL is a usage error.
fn failure(error: &Error, name: &str) -> Failure {
    let exit = if matches!(error.code(), "invalid_option" | "invalid_url") {
        2
    } else {
        1
    };
    let mut message = format!("{name}: {error}");
    // An option is named as it is given here: its flag, not the library's name for it.
    if error.code() == "invalid_option" {
        for (option, flag) in OPTION_FLAGS {
            message = message.replacen(
                &format!("invalid {option} "),
                &format!("invalid {flag} "),
                1,
            );
        }
    }
    Failure {
        code: error.code(),
        message,
        exit,
    }
}

/// The flags that take a number: their library name and what they accept, as the library
/// says it.
const NUMBER_FLAGS: [(&str, &str, &str); 5] = [
    ("--max-tokens", "max_tokens", "an integer of at least 1"),
    (
        "--http-status",
        "http_status",
        "an HTTP status code from 100 to 599",
    ),
    (
        "--max-input-bytes",
        "max_input_bytes",
        "an integer from 1 to 1073741824",
    ),
    ("--max-depth", "max_depth", "an integer from 1 to 1024"),
    (
        "--max-requests",
        "max_requests",
        "a number of requests from 1 to 3",
    ),
];

/// The `invalid_option` failure for a number flag whose value is not a number it accepts (a
/// negative or decimal number, a word, a number out of the type's or the flag's range), which
/// the argument parser found before the library could check it.
fn number_error(error: &clap::Error) -> Option<Failure> {
    use clap::error::{ContextKind, ContextValue, ErrorKind};
    if !matches!(
        error.kind(),
        ErrorKind::ValueValidation | ErrorKind::InvalidValue
    ) {
        return None;
    }
    let (Some(ContextValue::String(arg)), Some(ContextValue::String(value))) = (
        error.get(ContextKind::InvalidArg),
        error.get(ContextKind::InvalidValue),
    ) else {
        return None;
    };
    // A missing value keeps the parser's own message.
    if value.is_empty() {
        return None;
    }
    let (_, name, expected) = NUMBER_FLAGS
        .iter()
        .find(|(flag, ..)| arg.split(['=', ' ']).next() == Some(*flag))?;
    Some(failure(
        &Error::invalid_option(name, value, expected),
        "options",
    ))
}

/// The options whose library name is not their flag's.
const OPTION_FLAGS: [(&str, &str); 7] = [
    ("http_status", "--http-status"),
    ("max_tokens", "--max-tokens"),
    ("max_input_bytes", "--max-input-bytes"),
    ("max_depth", "--max-depth"),
    ("metadata_header", "--metadata"),
    ("js_render", "--js-render"),
    ("max_requests", "--max-requests"),
];

fn json(conversion: &Conversion) -> Result<String, Failure> {
    let mut text = serde_json::to_string_pretty(conversion).map_err(|error| {
        Failure::runtime(
            "internal_error",
            format!("cannot write the result as JSON: {error}"),
        )
    })?;
    text.push('\n');
    Ok(text)
}

/// A name for a new file in the same directory as `path`, which can replace it in one step. It
/// is short whatever `path`'s name is, so a name as long as a name may be can still be replaced.
fn beside(path: &std::path::Path) -> std::path::PathBuf {
    path.with_file_name(format!(".{}.htm-part", std::process::id()))
}

/// The output file exists and `--force` is not given.
fn exists(path: &std::path::Path) -> Failure {
    Failure::runtime(
        "io_error",
        format!("{} exists; give --force to overwrite it", path.display()),
    )
}

/// Writes to the output file, or to standard output, where a closed pipe (`htm page.html |
/// head`) is not a failure.
fn write_output(cli: &Cli, bytes: &[u8]) -> Result<(), Failure> {
    if let Some(path) = &cli.output {
        let failed = |error: io::Error| {
            Failure::runtime(
                "io_error",
                format!("cannot write {}: {error}", path.display()),
            )
        };
        if !cli.force {
            // A new file; one that appeared since the check is not replaced, and a write that
            // fails leaves nothing behind.
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|error| {
                    if error.kind() == ErrorKind::AlreadyExists {
                        exists(path)
                    } else {
                        failed(error)
                    }
                })?;
            if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                drop(file);
                let _ = std::fs::remove_file(path);
                return Err(failed(error));
            }
            return Ok(());
        }
        // With --force the text goes to a new file beside the old one, which then takes its
        // place: a write that fails keeps the old file, and a symbolic link is replaced, not
        // written through. The new file gets the old one's permissions, so a private file
        // stays private; until then only its owner can read it.
        let temporary = beside(path);
        let old = std::fs::symlink_metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|metadata| metadata.permissions());
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        if old.is_some() {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let written = options
            .open(&temporary)
            .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
            .and_then(|()| match old {
                Some(permissions) => std::fs::set_permissions(&temporary, permissions),
                None => Ok(()),
            })
            .and_then(|()| std::fs::rename(&temporary, path));
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temporary);
            return Err(failed(error));
        }
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    match stdout.write_all(bytes).and_then(|()| stdout.flush()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        Err(error) => Err(Failure::runtime(
            "io_error",
            format!("cannot write standard output: {error}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::guarded;

    #[test]
    fn a_panic_is_reported_with_its_place_and_never_its_message() {
        let failure = guarded(|| -> u8 { panic!("text of the page, or a key") }).err();
        assert!(failure.is_some(), "the closure panics");
        let Some(failure) = failure else { return };
        assert_eq!(failure.code, "internal_error");
        assert!(
            // Compared with forward slashes, whichever separator the place uses.
            failure
                .message
                .replace('\\', "/")
                .contains("crates/core/src/cli.rs:"),
            "{}",
            failure.message
        );
        assert!(
            !failure.message.contains("text of the page"),
            "{}",
            failure.message
        );
    }
}
