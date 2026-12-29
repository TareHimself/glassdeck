//! `glassdeck mcp`: an MCP server on stdin and stdout, which passes each tool call to the running app.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use glassdeck_mcp::{CALL_PATH, Call, ConnectionFile, FORMAT, Picture, Refusal, Writes, tools};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};

const NOT_OPEN: &str = "Glassdeck isn't open. Ask the user to open Glassdeck, then try again.";
/// Checking a large folder of shaders takes a while; past this, the app is stuck.
const LONGEST_CALL: Duration = Duration::from_secs(5 * 60);
const INSTRUCTIONS: &str = "Glassdeck draws widgets, key effects, backgrounds and key layers on the user's keyboard. These tools read the user's library and what the keyboard is set up with, explain the script API, \
                            check packages, show what they look like and put them in the library. To write a package, get `api_types` for its kind, `make` one in a project folder outside AppData, or `copy` one the user has, \
                            edit the files there, then `check` that folder, look at a `picture` of each package, or a `keyboard_picture` of all of it together, and `import` it. When a script does something you don't expect, `run` it to read what it prints and why it stopped; for a controller, `test_controller` says which layers it turns on; for something the user already applied, `script_log` says what its scripts printed. For what is where on the keyboard and with which options, use `keyboard` and `read`, which are text; use a picture for how something looks. The keyboard only changes once the user applies it in Glassdeck. `ask_to_apply` asks them to.";

/// Serves the AI program that started this, until it closes stdin.
pub fn run(connection_file: PathBuf) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().context("starting the MCP server")?;
    let served = runtime.block_on(serve(connection_file, tokio::io::stdin(), tokio::io::stdout()));
    // The AI program is gone, so a call that is still running has nobody to answer.
    runtime.shutdown_background();
    served
}

pub async fn serve(connection_file: PathBuf, input: impl AsyncRead + Send + Unpin + 'static, output: impl AsyncWrite + Send + Unpin + 'static) -> Result<()> {
    let client = Client { connection_file: connection_file.into() };
    client.serve((input, output)).await.context("starting the MCP connection")?.waiting().await.context("serving the MCP connection")?;
    Ok(())
}

/// It reads the connection file for each call, so the app can open, close and restart in between.
struct Client {
    connection_file: Arc<Path>,
}

impl ServerHandler for Client {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("glassdeck", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(&self, _: Option<PaginatedRequestParams>, _: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools().into_iter().map(described).collect()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let call = Call::parse(&request.name, Value::Object(request.arguments.unwrap_or_default())).map_err(|e| ErrorData::invalid_params(e, None))?;
        let file = Arc::clone(&self.connection_file);
        let answer = tokio::task::spawn_blocking(move || send(&file, &call).and_then(|answer| content(&call, answer))).await.unwrap_or_else(|e| Err(anyhow!("the call failed: {e}")));
        let result = match answer {
            Ok(answer) => CallToolResult::success(answer),
            Err(e) => CallToolResult::error(vec![ContentBlock::text(format!("{e:#}"))]),
        };
        Ok(result.into())
    }
}

fn described(tool: glassdeck_mcp::Tool) -> Tool {
    let Value::Object(arguments) = tool.arguments else { unreachable!("a tool's arguments are an object schema") };
    let annotations = ToolAnnotations::new().read_only(tool.writes == Writes::Nothing).destructive(tool.writes == Writes::Replaces).open_world(tool.internet);
    Tool::new(tool.name, tool.description, arguments).with_annotations(annotations)
}

/// A picture comes as an image, then the text about it.
fn content(call: &Call, answer: Value) -> Result<Vec<ContentBlock>> {
    if !matches!(call, Call::Picture(_) | Call::KeyboardPicture(_)) {
        return Ok(vec![ContentBlock::text(answer.to_string())]);
    }
    let Picture { mime_type, data, about } = serde_json::from_value(answer).context("reading the picture Glassdeck sent")?;
    Ok(vec![ContentBlock::image(data, mime_type), ContentBlock::text(serde_json::to_string(&about)?)])
}

/// Has the running app do `call`.
fn send(connection_file: &Path, call: &Call) -> Result<Value> {
    let connection = read_connection(connection_file)?;
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).proxy(None).timeout_global(Some(LONGEST_CALL)).build().into();
    let sent = agent.post(format!("http://127.0.0.1:{}{CALL_PATH}", connection.port)).header("Authorization", format!("Bearer {}", connection.token)).send_json(call);
    let mut response = match sent {
        Ok(response) => response,
        Err(ureq::Error::Timeout(_)) => bail!("Glassdeck didn't answer in {} minutes. Ask the user to restart it.", LONGEST_CALL.as_secs() / 60),
        Err(e) => return Err(not_open(&e)),
    };
    let refused = !response.status().is_success();
    let body = response.body_mut().with_config().limit(u64::MAX);
    if refused {
        let refusal: Refusal = body.read_json().map_err(|e| not_open(&e))?;
        bail!("{}", refusal.error);
    }
    body.read_json().map_err(|e| not_open(&e))
}

fn not_open(why: &ureq::Error) -> anyhow::Error {
    anyhow!("{NOT_OPEN} ({why})")
}

fn read_connection(file: &Path) -> Result<ConnectionFile> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!(NOT_OPEN),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    let connection: ConnectionFile = serde_json::from_str(&text).with_context(|| format!("reading {}", file.display()))?;
    ensure!(connection.format == FORMAT, "the open Glassdeck and this glassdeck.exe are different versions. Ask the user to restart Glassdeck and this program.");
    Ok(connection)
}
