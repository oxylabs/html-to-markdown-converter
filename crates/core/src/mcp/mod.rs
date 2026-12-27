//! The MCP server (the `cli` feature): a local server on standard input and output that gives
//! agents clean Markdown from web pages and HTML, the page's main content by default or the whole
//! page. The command is `htm mcp`; an MCP client starts it from its configuration.
//!
//! Its tools are `convert`, which returns the Markdown, and `convert_to_file`, which
//! writes it to a `.md` file. Each call takes one source: `url` (a web page, fetched through the
//! Oxylabs Web API; paid, and needs `OXYLABS_WEB_API_KEY`), `path` (an HTML file) or `html` (HTML
//! text). The agent skill that explains them is [`SKILL`].
//!
//! In Rust, the server is configured from the environment ([`Config::from_env`]) or in code, and
//! started with [`serve`]; it ends when standard input closes. Only MCP messages are written to
//! standard output.

use std::collections::VecDeque;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::fetch::Client;
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
    GetSkillRequestParams, GetSkillResult, Implementation, InitializeResult, ListResourcesResult,
    ListSkillsResult, ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams,
    ReadResourceResponse, ServerCapabilities,
};
use rmcp::service::{NotificationContext, RequestContext};
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};

mod cache;
pub(crate) mod files;
mod instructions;
mod parts;
mod skill;
mod tools;
mod workspace;

pub use skill::SKILL;

/// The variable that lists more directories the tools may read and write, besides the
/// workspace, separated as in `PATH`.
pub const ALLOWED_DIRS_VARIABLE: &str = "HTM_ALLOWED_DIRS";

/// The variable that sets how long a call that fetches through the Oxylabs Web API may take.
pub const TIMEOUT_VARIABLE: &str = "HTM_MCP_TIMEOUT_SECS";

/// How long a call that fetches through the Oxylabs Web API may take by default, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 180;

/// Tool calls allowed per minute, across the whole server.
const CALLS_PER_MINUTE: usize = 60;

/// The largest message read: a 10 MiB page as a JSON string, where quotes and line breaks are
/// escaped, still fits.
const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// How long clients may keep the tool list: it never changes while the server runs.
const TOOL_LIST_TTL_MS: u64 = 3_600_000;

/// The server's settings.
#[derive(Clone, Debug, Default)]
pub struct Config {
    allowed_dirs: Vec<PathBuf>,
    oxylabs: Option<Client>,
    timeout_secs: Option<u64>,
    /// How long one conversion may take; [`tools::CONVERSION_TIMEOUT`] unless a test sets it.
    conversion_limit: Option<Duration>,
}

impl Config {
    /// The settings from [`ALLOWED_DIRS_VARIABLE`] and [`TIMEOUT_VARIABLE`], and the Oxylabs
    /// Web API client from its own variables (`OXYLABS_WEB_API_KEY` and others, or a `.env`
    /// file in the current directory or the nearest parent that has one). Entries of the
    /// directory list that are not directories are left out, each with a note on standard
    /// error.
    ///
    /// # Errors
    ///
    /// A message naming the variable when a value cannot be used.
    pub fn from_env() -> Result<Config, String> {
        let mut config = Config {
            oxylabs: Client::from_env_if_set().map_err(|error| error.to_string())?,
            ..Config::default()
        };
        // An empty value is a setting left out: a client configuration can write a setting it
        // leaves out that way.
        if let Some(value) = std::env::var_os(TIMEOUT_VARIABLE)
            .filter(|value| !value.to_string_lossy().trim().is_empty())
        {
            let secs = value
                .to_str()
                .and_then(|value| value.trim().parse::<u64>().ok())
                .filter(|secs| (1..=3600).contains(secs))
                .ok_or_else(|| {
                    format!("{TIMEOUT_VARIABLE} must be a whole number of seconds from 1 to 3600")
                })?;
            config.timeout_secs = Some(secs);
        }
        if let Some(list) = std::env::var_os(ALLOWED_DIRS_VARIABLE) {
            for dir in std::env::split_paths(&list).filter(|dir| !dir.as_os_str().is_empty()) {
                match std::fs::canonicalize(&dir) {
                    Ok(path) if path.is_dir() => config.allowed_dirs.push(path),
                    _ => eprintln!(
                        "htm mcp: {} in {ALLOWED_DIRS_VARIABLE} is not a directory; left out",
                        dir.display()
                    ),
                }
            }
        }
        Ok(config)
    }

    /// Adds a directory the tools may read and write besides the workspace. It should be
    /// canonical (symbolic links resolved), as [`Config::from_env`] makes it.
    #[must_use]
    pub fn with_allowed_dir(mut self, dir: PathBuf) -> Config {
        self.allowed_dirs.push(dir);
        self
    }

    /// The Oxylabs Web API client that fetches pages given by URL. Its fetch options
    /// ([`Client::fetch_options`]) apply to every call: a call's `js_render` and `location`
    /// replace the client's when the call gives them, and a call takes at most the shorter of
    /// the client's time limit and the server's ([`TIMEOUT_VARIABLE`]).
    #[must_use]
    pub fn with_client(mut self, client: Client) -> Config {
        self.oxylabs = Some(client);
        self
    }

    fn timeout_secs(&self) -> u64 {
        self.timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS)
    }

    fn conversion_limit(&self) -> Duration {
        self.conversion_limit.unwrap_or(tools::CONVERSION_TIMEOUT)
    }
}

/// Serves MCP on standard input and output until standard input closes. Conversions still
/// running then are stopped, and not waited for.
///
/// # Errors
///
/// When the runtime cannot start or the transport fails.
pub fn serve(config: Config) -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    if std::io::stdin().is_terminal() {
        eprintln!("{}", banner(&config));
    }
    let served = runtime.block_on(async {
        let (stdin, stdout) = rmcp::transport::stdio();
        let transport = rmcp::transport::async_rw::AsyncRwTransport::new(stdin, stdout)
            .with_max_line_length(MAX_MESSAGE_BYTES);
        let server = match Server::new(config).serve(transport).await {
            Ok(server) => server,
            // Standard input closed before a client said anything: nothing went wrong.
            Err(rmcp::service::ServerInitializeError::ConnectionClosed(_)) => return Ok(()),
            Err(error) => return Err(std::io::Error::other(error)),
        };
        server.waiting().await.map_err(std::io::Error::other)?;
        Ok(())
    });
    // Dropping the calls still running stops their conversions; their threads are not waited
    // for, so the server ends with its client.
    runtime.shutdown_background();
    served
}

/// What `htm mcp` says when it is started in a terminal instead of by an MCP client.
fn banner(config: &Config) -> String {
    let key = if config.oxylabs.is_some() {
        "set"
    } else {
        "not set, so pages cannot be fetched by URL"
    };
    format!(
        "htm mcp: the MCP server is running, on standard input and output.\n\
         MCP clients (Claude Code, Cursor, Claude Desktop and others) start this command \
         themselves: add it to a client's configuration instead of running it here.\n\
         Tools: convert, convert_to_file. Oxylabs key: {key}.\n\
         Files: {}.\n\
         Waiting for an MCP client's messages; press Ctrl-C to stop.",
        workspace::describe_settings(&config.allowed_dirs)
    )
}

#[derive(Clone)]
struct Server {
    config: Arc<Config>,
    calls: Arc<Mutex<VecDeque<Instant>>>,
    workspace: Arc<workspace::Workspace>,
    cache: Arc<cache::Cache>,
    conversions: Arc<tools::Conversions>,
}

impl Server {
    fn new(config: Config) -> Server {
        Server {
            workspace: Arc::new(workspace::Workspace::new(config.allowed_dirs.clone())),
            config: Arc::new(config),
            calls: Arc::default(),
            cache: Arc::default(),
            conversions: Arc::default(),
        }
    }

    /// `text` without the server's key, for errors that repeat what the client sent.
    fn redact(&self, text: String) -> String {
        match &self.config.oxylabs {
            Some(client) => client.redact(&text),
            None => text,
        }
    }

    /// Counts a call, or says how long to wait when the minute's calls are used up.
    fn admit(&self) -> Result<(), Duration> {
        let now = Instant::now();
        let minute = Duration::from_secs(60);
        let Ok(mut calls) = self.calls.lock() else {
            return Ok(());
        };
        while calls
            .front()
            .is_some_and(|&call| now.duration_since(call) >= minute)
        {
            calls.pop_front();
        }
        if calls.len() >= CALLS_PER_MINUTE {
            let oldest = calls.front().copied().unwrap_or(now);
            return Err(minute.saturating_sub(now.duration_since(oldest)));
        }
        calls.push_back(now);
        Ok(())
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> InitializeResult {
        let capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_skills()
            .build();
        InitializeResult::new(capabilities)
            .with_server_info(Implementation::new("htm", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions::instructions(&self.config))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(ListResourcesResult::with_all_items(vec![skill::resource()]))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        skill::read(&request.uri).map(Into::into).ok_or_else(|| {
            ErrorData::resource_not_found(
                self.redact(format!(
                    "there is no resource {:?}; the skill is {}",
                    request.uri,
                    skill::URI
                )),
                None,
            )
        })
    }

    async fn list_skills(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListSkillsResult, ErrorData> {
        Ok(ListSkillsResult::with_all_items(vec![skill::entry()]))
    }

    async fn get_skill(
        &self,
        request: GetSkillRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetSkillResult, ErrorData> {
        if request.uri == skill::URI {
            Ok(GetSkillResult::new(skill::entry()))
        } else {
            Err(ErrorData::invalid_params(
                self.redact(format!(
                    "there is no skill {:?}; the skill is {}",
                    request.uri,
                    skill::URI
                )),
                None,
            ))
        }
    }

    async fn on_roots_list_changed(&self, _context: NotificationContext<RoleServer>) {
        self.workspace.forget_roots();
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::list(&self.config))
            .with_ttl_ms(TOOL_LIST_TTL_MS)
            .with_cache_scope(CacheScope::Public))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if !tools::exists(&request.name) {
            return Err(ErrorData::invalid_params(
                self.redact(format!(
                    "there is no tool named {:?}; the tools are {}",
                    request.name,
                    tools::NAMES.join(" and ")
                )),
                None,
            ));
        }
        if let Err(wait) = self.admit() {
            return Ok(CallToolResult::error(vec![ContentBlock::text(format!(
                "too many calls: this server takes {CALLS_PER_MINUTE} a minute; try again in {} s",
                wait.as_secs().max(1)
            ))])
            .into());
        }
        let dirs = if tools::uses_files(&request) {
            self.workspace.dirs(&context).await
        } else {
            workspace::Dirs::default()
        };
        let call = tools::Call {
            config: Arc::clone(&self.config),
            cache: Arc::clone(&self.cache),
            conversions: Arc::clone(&self.conversions),
            dirs,
        };
        Ok(call.run(request).await.into())
    }
}
