//! The agent API as MCP tools over stdio.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;

use olivin_agent_api::{Access, Client, ClientError, Method, ParamKind, methods};
use serde_json::{Map, Value, json};

use crate::{CLIENT_NAME, Failure, Surroundings, access_name, client_failure, client_for, error_json};

const MODERN: &str = "2026-07-28";
const VERSIONS: &[&str] = &[MODERN, "2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT_INFO_KEY: &str = "io.modelcontextprotocol/clientInfo";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

/// Where the schemas of `schema/<revision>/` put the server instructions: `instructions` in the result of
/// `initialize` (2024-11-05 to 2025-11-25) and in the result of `server/discover` (2026-07-28).
const INSTRUCTIONS: &str = "Olivine is a local knowledge base of Markdown notes; these tools read and change the \
open vault and the window of its desktop app. An error with the code permission_denied means the profile of this \
agent may not make that call: the needs field names the rule, and the user has to allow it on the settings page \"Agents\". Tell the user that rule instead of retrying, and never print a token. The skill olivine explains the \
params, the vault and the profile.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Revision {
    Modern,
    November2025,
    June2025,
    March2025,
    November2024,
}

impl Revision {
    fn legacy(requested: &str) -> (Self, &str) {
        match requested {
            "2025-06-18" => (Self::June2025, requested),
            "2025-03-26" => (Self::March2025, requested),
            "2024-11-05" => (Self::November2024, requested),
            _ => (Self::November2025, "2025-11-25"),
        }
    }
}

pub(super) fn serve(
    run_dir: &Path,
    agents_file: &Path,
    surroundings: &Surroundings,
    input: &mut dyn Read,
    output: &mut dyn Write,
) -> io::Result<()> {
    let mut session = Session::new(run_dir, agents_file, surroundings);
    let mut input = BufReader::new(input);
    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line)? != 0 {
        if let Some(response) = session.message(&line) {
            serde_json::to_writer(&mut *output, &response)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
        line.clear();
    }
    Ok(())
}

struct Session<'a> {
    run_dir: &'a Path,
    agents_file: &'a Path,
    surroundings: &'a Surroundings,
    legacy: Option<Revision>,
    client: Option<Client>,
}

impl<'a> Session<'a> {
    fn new(run_dir: &'a Path, agents_file: &'a Path, surroundings: &'a Surroundings) -> Self {
        Self { run_dir, agents_file, surroundings, legacy: None, client: None }
    }

    fn message(&mut self, line: &[u8]) -> Option<Value> {
        let msg = match serde_json::from_slice(line) {
            Ok(msg) => msg,
            Err(_) => return Some(self.error(None, rpc_error(-32700, "Could not parse JSON"), false)),
        };
        if let Value::Array(batch) = msg {
            if self.legacy != Some(Revision::March2025) || batch.is_empty() {
                return Some(self.error(None, invalid_request(), false));
            }
            let responses: Vec<_> = batch.iter().filter_map(|msg| self.request(msg, true)).collect();
            return (!responses.is_empty()).then_some(Value::Array(responses));
        }
        self.request(&msg, false)
    }

    fn request(&mut self, msg: &Value, in_batch: bool) -> Option<Value> {
        let id = msg.get("id").filter(|id| id.is_string() || id.is_i64() || id.is_u64());
        let method = msg.get("method").and_then(Value::as_str);
        let params = msg.get("params");
        let Some(method) = method.filter(|_| {
            msg.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
                && (msg.get("id").is_none() || id.is_some())
                && msg.get("result").is_none()
                && msg.get("error").is_none()
        }) else {
            let modern = method == Some("server/discover") || params.is_some_and(has_modern_metadata);
            return Some(self.error(id, invalid_request(), modern));
        };
        // No server-initiated requests and no notification has a reply.
        // In particular, notifications/initialized needs no state beyond the negotiated revision.
        let id = id?;
        let response = if params.is_none_or(Value::is_object) {
            self.dispatch(method, params.unwrap_or(&Value::Null), in_batch)
        } else {
            Err(invalid_params("params must be an object"))
        };
        Some(match response {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => self.error(Some(id), error, false),
        })
    }

    fn error(&self, id: Option<&Value>, error: Value, modern: bool) -> Value {
        if let Some(id) = id {
            json!({"jsonrpc": "2.0", "id": id, "error": error})
        } else if !modern
            && matches!(self.legacy, Some(Revision::June2025 | Revision::March2025 | Revision::November2024))
        {
            json!({"jsonrpc": "2.0", "id": null, "error": error})
        } else {
            json!({"jsonrpc": "2.0", "error": error})
        }
    }

    fn dispatch(&mut self, method: &str, params: &Value, in_batch: bool) -> Result<Value, Value> {
        let meta = params.get("_meta").unwrap_or(&Value::Null);
        if params.get("_meta").is_some() && !meta.is_object() {
            return Err(invalid_params("_meta must be an object"));
        }
        if has_modern_metadata(params) || (self.legacy.is_none() && method == "server/discover") {
            if in_batch {
                return Err(invalid_request());
            }
            validate_modern(meta)?;
            return self.operation(Revision::Modern, method, params);
        }
        match method {
            "initialize" if in_batch => Err(invalid_request()),
            "initialize" => self.initialize(params),
            "ping" => Ok(json!({})),
            "tools/list" | "tools/call" => {
                let revision =
                    self.legacy.ok_or_else(|| invalid_params("Send initialize or modern request metadata"))?;
                self.operation(revision, method, params)
            }
            _ => Err(unknown_method(method)),
        }
    }

    fn initialize(&mut self, params: &Value) -> Result<Value, Value> {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        let capabilities = params.get("capabilities").is_some_and(Value::is_object);
        let client_info = params.get("clientInfo").is_some_and(valid_client_info);
        let Some(requested) = requested.filter(|_| capabilities && client_info) else {
            return Err(invalid_params("initialize requires protocolVersion, capabilities and clientInfo"));
        };
        let (revision, version) = Revision::legacy(requested);
        self.legacy = Some(revision);
        Ok(json!({
            "protocolVersion": version,
            "capabilities": {"tools": {}},
            "serverInfo": server_info(),
            "instructions": INSTRUCTIONS
        }))
    }

    fn operation(&mut self, revision: Revision, method: &str, params: &Value) -> Result<Value, Value> {
        let mut result = match method {
            "server/discover" => json!({
                "supportedVersions": VERSIONS,
                "capabilities": {"tools": {}},
                "instructions": INSTRUCTIONS
            }),
            "tools/list" => {
                if params.get("cursor").is_some() {
                    return Err(invalid_params("No tool-list cursor was issued"));
                }
                let tools: Vec<_> = tool_methods().map(|method| tool(method, revision)).collect();
                json!({"tools": tools})
            }
            "tools/call" => self.tool_call(revision, params)?,
            _ => return Err(unknown_method(method)),
        };
        if revision == Revision::Modern
            && let Some(result) = result.as_object_mut()
        {
            result.insert("resultType".into(), json!("complete"));
            result.insert("_meta".into(), json!({SERVER_INFO_KEY: server_info()}));
            if method != "tools/call" {
                // Discovery and the tool list depend only on this binary, not a vault or profile.
                result.insert("ttlMs".into(), json!(60_000));
                result.insert("cacheScope".into(), json!("public"));
            }
        }
        Ok(result)
    }

    fn tool_call(&mut self, revision: Revision, params: &Value) -> Result<Value, Value> {
        let name =
            params.get("name").and_then(Value::as_str).ok_or_else(|| invalid_params("A tool name is required"))?;
        let method = tool_methods().find(|method| tool_name(method) == name);
        let method = method.ok_or_else(|| invalid_params(format!("No such tool: {name}")))?;
        let arguments = match params.get("arguments") {
            Some(Value::Object(args)) => args.clone(),
            None => Map::new(),
            _ => return Err(invalid_params("Tool arguments must be an object")),
        };
        if let Err(message) = validate_arguments(method, &arguments) {
            return Ok(json!({"content": [{"type": "text", "text": message}], "isError": true}));
        }
        Ok(match self.call(method, arguments) {
            Ok(value) => tool_content(revision, value),
            Err(failure) => {
                let error = match failure {
                    Failure::App { code, message, needs } => error_json(code, &message, needs.as_deref()),
                    Failure::Use(message) => error_json("io", &message, None),
                };
                json!({"content": text_content(&error), "isError": true})
            }
        })
    }

    fn call(&mut self, method: &Method, args: Map<String, Value>) -> Result<Value, Failure> {
        let client = match &mut self.client {
            Some(client) => client,
            None => self.client.insert(client_for(self.run_dir, self.agents_file, self.surroundings)?),
        };
        let result = client.call(method.name, args);
        if matches!(result, Err(ClientError::Io(_) | ClientError::Protocol(_))) {
            // Do not retry this call: the app might have acted before disconnecting.
            self.client = None;
        }
        result.map_err(client_failure)
    }
}

fn has_modern_metadata(params: &Value) -> bool {
    params.get("_meta").is_some_and(|meta| {
        [VERSION_KEY, CAPABILITIES_KEY, CLIENT_INFO_KEY, "io.modelcontextprotocol/logLevel"]
            .iter()
            .any(|key| meta.get(*key).is_some())
    })
}

fn validate_modern(meta: &Value) -> Result<(), Value> {
    let version = meta
        .get(VERSION_KEY)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_params("Missing protocol version in _meta"))?;
    if !VERSIONS.contains(&version) {
        return Err(json!({
            "code": -32022, "message": "Protocol version not supported",
            "data": {"supported": VERSIONS, "requested": version}
        }));
    }
    if version != MODERN {
        return Err(invalid_params("This revision requires initialize"));
    }
    if !meta.get(CAPABILITIES_KEY).is_some_and(Value::is_object) {
        return Err(invalid_params("Missing client capabilities object in _meta"));
    }
    if !meta.get(CLIENT_INFO_KEY).is_none_or(valid_client_info) {
        return Err(invalid_params("Client info must have a name and a version"));
    }
    Ok(())
}

fn valid_client_info(info: &Value) -> bool {
    info.get("name").is_some_and(Value::is_string) && info.get("version").is_some_and(Value::is_string)
}

fn server_info() -> Value {
    json!({"name": CLIENT_NAME, "version": env!("CARGO_PKG_VERSION")})
}

fn invalid_request() -> Value {
    rpc_error(-32600, "Invalid MCP message")
}

fn unknown_method(method: &str) -> Value {
    rpc_error(-32601, format!("No such MCP method: {method}"))
}

fn invalid_params(message: impl Into<String>) -> Value {
    rpc_error(-32602, message)
}

fn rpc_error(code: i32, message: impl Into<String>) -> Value {
    json!({"code": code, "message": message.into()})
}

fn tool_methods() -> impl Iterator<Item = &'static Method> {
    methods().iter().filter(|method| !matches!(method.name, "events.subscribe" | "app.methods"))
}

fn tool_name(method: &Method) -> String {
    method.name.replace('.', "_")
}

fn tool(method: &Method, revision: Revision) -> Value {
    let properties: Map<_, _> =
        method.params.iter().map(|param| (param.name.into(), param_schema(param.kind))).collect();
    let required: Vec<_> = method.params.iter().filter(|param| param.required).map(|param| param.name).collect();
    let mut tool = json!({
        "name": tool_name(method),
        "description": format!("{} ({})", method.summary, access_name(method.access)),
        "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false}
    });
    if revision != Revision::November2024
        && method.access == Access::Read
        && let Some(tool) = tool.as_object_mut()
    {
        tool.insert("annotations".into(), json!({"readOnlyHint": true}));
    }
    tool
}

fn param_schema(kind: ParamKind) -> Value {
    match kind {
        ParamKind::Text => json!({"type": "string"}),
        ParamKind::Integer => json!({"type": "integer"}),
        ParamKind::Flag => json!({"type": "boolean"}),
        ParamKind::List => json!({"type": "array", "items": {"type": "string"}}),
        ParamKind::Json => json!({}),
    }
}

fn validate_arguments(method: &Method, args: &Map<String, Value>) -> Result<(), String> {
    for key in args.keys() {
        if !method.params.iter().any(|param| param.name == key) {
            return Err(format!("Unexpected tool argument: {key}"));
        }
    }
    for param in method.params {
        let Some(value) = args.get(param.name) else {
            if param.required {
                return Err(format!("Missing tool argument: {}", param.name));
            }
            continue;
        };
        let valid = match param.kind {
            ParamKind::Text => value.is_string(),
            ParamKind::Integer => value.is_i64(),
            ParamKind::Flag => value.is_boolean(),
            ParamKind::List => value.as_array().is_some_and(|items| items.iter().all(Value::is_string)),
            ParamKind::Json => true,
        };
        if !valid {
            return Err(format!("Wrong kind of tool argument: {}", param.name));
        }
    }
    Ok(())
}

fn text_content(value: &Value) -> Value {
    json!([{"type": "text", "text": value.to_string()}])
}

fn tool_content(revision: Revision, value: Value) -> Value {
    let content = text_content(&value);
    if revision == Revision::Modern
        || (matches!(revision, Revision::November2025 | Revision::June2025) && value.is_object())
    {
        json!({"content": content, "structuredContent": value})
    } else {
        json!({"content": content})
    }
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod mcp_tests;
