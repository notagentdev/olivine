//! The command line program of the agent API: one method of a running Olivine app per call, JSON in and out.
//! `docs/contracts.md`, "olivin-cli: the command line program".

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use olivin_agent_api::{
    Access, Agents, Client, ClientError, Endpoint, Method, Param, ParamKind, endpoints, method, methods,
};
use serde_json::{Map, Value, json};

mod mcp;
mod tasks;

const CLIENT_NAME: &str = "olivin-cli";

const USAGE: &str = "\
usage: olivin-cli [--vault <path>] [--profile <name> | --token <token>] <method> [<param>=<value> ...]
       olivin-cli methods | vaults | events [<kind> ...]
       olivin-cli [--vault <path>] [--profile <name> | --token <token>] mcp
a text param written @<file> reads a file, - reads standard input
";

/// Where the program runs: the three variables and the folder it was started in.
#[derive(Clone, Debug, Default)]
pub struct Surroundings {
    pub vault: Option<String>,
    pub token: Option<String>,
    pub profile: Option<String>,
    pub cwd: PathBuf,
}

impl Surroundings {
    /// The variables of this process and its current folder.
    pub fn current() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok(), std::env::current_dir().unwrap_or_default())
    }

    /// The same, from a variable lookup and a current folder: the form tests use.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>, cwd: PathBuf) -> Self {
        Self {
            vault: lookup("OLIVIN_AGENT_VAULT"),
            token: lookup("OLIVIN_AGENT_TOKEN"),
            profile: lookup("OLIVIN_AGENT_PROFILE"),
            cwd,
        }
    }

    /// The variables and folder, with the options of this call on top: an option wins over a variable.
    fn merged(&self, options: &Options) -> Self {
        Self {
            vault: options.vault.clone().or_else(|| self.vault.clone()),
            token: options.token.clone().or_else(|| self.token.clone()),
            profile: options.profile.clone().or_else(|| self.profile.clone()),
            cwd: self.cwd.clone(),
        }
    }
}

/// The options before the method: `--vault`, `--token`, `--profile`.
#[derive(Default)]
struct Options {
    vault: Option<String>,
    token: Option<String>,
    profile: Option<String>,
}

/// Runs the program and gives its exit code: 0 done, 1 an error of the API or before the call, 2 wrong use.
pub fn run(
    args: &[String],
    surroundings: &Surroundings,
    agents_file: &Path,
    run_dir: &Path,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    match execute(args, surroundings, agents_file, run_dir, stdin, stdout) {
        Ok(()) => 0,
        Err(Failure::Use(message)) => {
            let _ = writeln!(stderr, "{message}");
            2
        }
        Err(Failure::App { code, message, needs }) => {
            let _ = writeln!(stderr, "{}", pretty(&error_json(code, &message, needs.as_deref())));
            1
        }
    }
}

enum Failure {
    /// Wrong use: one sentence, exit 2, before any connection.
    Use(String),
    /// A failure with the form of an API error, exit 1.
    App { code: &'static str, message: String, needs: Option<String> },
}

enum Request {
    Help,
    Methods,
    Vaults,
    Events(Vec<String>),
    Mcp,
    Call { method: &'static Method, params: Map<String, Value> },
    Words(tasks::Words),
}

fn execute(
    args: &[String],
    surroundings: &Surroundings,
    agents_file: &Path,
    run_dir: &Path,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
) -> Result<(), Failure> {
    if args.is_empty() {
        return Err(wrong_use(USAGE));
    }
    let (options, request) = parse(args, stdin)?;
    let surroundings = surroundings.merged(&options);
    match request {
        Request::Help => {
            let _ = write!(stdout, "{USAGE}{}", tasks::USAGE);
            Ok(())
        }
        Request::Methods => {
            let _ = write!(stdout, "{}", method_list());
            Ok(())
        }
        Request::Vaults => {
            let _ = writeln!(stdout, "{}", pretty(&vaults_json(run_dir)));
            Ok(())
        }
        Request::Events(kinds) => events(run_dir, agents_file, &surroundings, &kinds, stdout),
        Request::Mcp => mcp::serve(run_dir, agents_file, &surroundings, stdin, stdout).map_err(io_failure),
        Request::Words(words) => {
            let mut client = client_for(run_dir, agents_file, &surroundings)?;
            tasks::run(&words, &mut client, stdout)
        }
        Request::Call { method, params } => {
            let mut client = client_for(run_dir, agents_file, &surroundings)?;
            let result = client.call(method.name, params).map_err(client_failure)?;
            let _ = writeln!(stdout, "{}", pretty(&result));
            Ok(())
        }
    }
}

fn parse(args: &[String], stdin: &mut dyn Read) -> Result<(Options, Request), Failure> {
    let mut options = Options::default();
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        let slot = match arg.as_str() {
            "--help" => return Ok((options, Request::Help)),
            "--vault" => &mut options.vault,
            "--token" => &mut options.token,
            "--profile" => &mut options.profile,
            other if other.starts_with('-') && other != "-" => {
                return Err(wrong_use(format!("olivin-cli has no option {other}")));
            }
            _ => break,
        };
        index += 1;
        let Some(value) = args.get(index) else {
            return Err(wrong_use(format!("option {} needs a value", arg.as_str())));
        };
        *slot = Some(value.clone());
        index += 1;
    }

    let Some(name) = args.get(index).map(String::as_str) else {
        return Err(wrong_use(USAGE));
    };
    let rest = args.get(index + 1..).unwrap_or_default();
    match name {
        "methods" => Ok((options, Request::Methods)),
        "vaults" => Ok((options, Request::Vaults)),
        "events" => Ok((options, Request::Events(rest.to_vec()))),
        "task" | "time" | "pomodoro" => Ok((options, Request::Words(tasks::parse(name, rest)?))),
        "mcp" if rest.is_empty() => Ok((options, Request::Mcp)),
        "mcp" => Err(wrong_use("mcp takes no arguments")),
        other => {
            let Some(found) = method(other) else {
                return Err(wrong_use(format!("olivin-cli has no method \"{other}\"")));
            };
            Ok((options, Request::Call { method: found, params: call_params(found, rest, stdin)? }))
        }
    }
}

fn call_params(found: &'static Method, args: &[String], stdin: &mut dyn Read) -> Result<Map<String, Value>, Failure> {
    let mut values = Map::new();
    let mut read_stdin = false;
    for arg in args {
        let (name, text) = match arg.split_once('=') {
            Some((name, text)) => (name, Some(text)),
            None => (arg.as_str(), None),
        };
        let Some(param) = found.params.iter().find(|param| param.name == name) else {
            return Err(wrong_use(format!("{} has no param \"{name}\"", found.name)));
        };
        let value = param_value(param, text, stdin, &mut read_stdin)?;
        values.insert(name.to_string(), value);
    }
    for param in found.params.iter().filter(|param| param.required) {
        if !values.contains_key(param.name) {
            return Err(wrong_use(format!("{} needs the param \"{}\"", found.name, param.name)));
        }
    }
    Ok(values)
}

fn param_value(
    param: &Param,
    text: Option<&str>,
    stdin: &mut dyn Read,
    read_stdin: &mut bool,
) -> Result<Value, Failure> {
    match (param.kind, text) {
        (ParamKind::Flag, None | Some("true")) => Ok(Value::Bool(true)),
        (ParamKind::Flag, Some("false")) => Ok(Value::Bool(false)),
        (ParamKind::Flag, Some(other)) => {
            Err(wrong_use(format!("param \"{}\" is a flag: true or false, not \"{other}\"", param.name)))
        }
        (_, None) => Err(wrong_use(format!("param \"{}\" needs a value", param.name))),
        (ParamKind::Text, Some(text)) => Ok(Value::String(text_value(text, stdin, read_stdin)?)),
        (ParamKind::Integer, Some(text)) => text
            .parse::<i64>()
            .map(Value::from)
            .map_err(|_| wrong_use(format!("param \"{}\" is a whole number, not \"{text}\"", param.name))),
        (ParamKind::List, Some(text)) => Ok(Value::Array(if text.is_empty() {
            Vec::new()
        } else {
            text.split(',').map(|item| Value::String(item.to_string())).collect()
        })),
        (ParamKind::Json, Some(text)) => {
            serde_json::from_str(text).map_err(|err| wrong_use(format!("param \"{}\" is JSON: {err}", param.name)))
        }
    }
}

fn text_value(text: &str, stdin: &mut dyn Read, read_stdin: &mut bool) -> Result<String, Failure> {
    if text == "-" {
        if *read_stdin {
            return Err(wrong_use("standard input can be read only once per call".to_string()));
        }
        *read_stdin = true;
        let mut buffer = String::new();
        stdin.read_to_string(&mut buffer).map_err(io_failure)?;
        return Ok(buffer);
    }
    match text.strip_prefix('@') {
        Some(path) => fs::read_to_string(path).map_err(io_failure),
        None => Ok(text.to_string()),
    }
}

fn client_for(run_dir: &Path, agents_file: &Path, surroundings: &Surroundings) -> Result<Client, Failure> {
    let endpoint = find_app(run_dir, surroundings)?;
    let token = find_token(agents_file, surroundings)?;
    Client::connect(endpoint.port, &token, CLIENT_NAME).map_err(client_failure)
}

fn find_app(run_dir: &Path, surroundings: &Surroundings) -> Result<Endpoint, Failure> {
    let running = endpoints(run_dir);
    let found = match surroundings.vault.as_deref() {
        Some(wanted) => running.iter().find(|endpoint| same_path(&endpoint.vault, Path::new(wanted))),
        None => running
            .iter()
            .find(|endpoint| holds(&endpoint.vault, &surroundings.cwd))
            .or_else(|| if running.len() == 1 { running.first() } else { None }),
    };
    found.cloned().ok_or_else(|| no_app(&running, surroundings))
}

fn find_token(agents_file: &Path, surroundings: &Surroundings) -> Result<String, Failure> {
    if let Some(token) = &surroundings.token {
        return Ok(token.clone());
    }
    let agents = Agents::load_from(agents_file);
    let name = surroundings.profile.as_deref().unwrap_or("default");
    agents
        .profiles
        .iter()
        .find(|profile| profile.name == name)
        .map(|profile| profile.token.clone())
        .ok_or_else(|| app_failure("no_token", format!("no profile \"{name}\" in {}", agents_file.display())))
}

fn events(
    run_dir: &Path,
    agents_file: &Path,
    surroundings: &Surroundings,
    kinds: &[String],
    stdout: &mut dyn Write,
) -> Result<(), Failure> {
    let mut client = client_for(run_dir, agents_file, surroundings)?;
    let mut params = Map::new();
    if !kinds.is_empty() {
        params.insert("kinds".to_string(), Value::Array(kinds.iter().cloned().map(Value::String).collect()));
    }
    client.call("events.subscribe", params).map_err(client_failure)?;
    loop {
        let event = match client.next_event() {
            Ok(event) => event,
            Err(ClientError::Io(_)) => return Ok(()),
            Err(err) => return Err(client_failure(err)),
        };
        let Ok(line) = serde_json::to_string(&event) else {
            return Ok(());
        };
        if writeln!(stdout, "{line}").is_err() {
            return Ok(());
        }
    }
}

fn vaults_json(run_dir: &Path) -> Value {
    Value::Array(
        endpoints(run_dir)
            .iter()
            .map(|endpoint| {
                json!({
                    "vault": endpoint.vault.display().to_string(),
                    "pid": endpoint.pid,
                    "port": endpoint.port,
                })
            })
            .collect(),
    )
}

fn method_list() -> String {
    let mut text = String::new();
    for entry in methods() {
        let params: Vec<String> = entry
            .params
            .iter()
            .map(|param| if param.required { format!("{}*", param.name) } else { param.name.to_string() })
            .collect();
        text.push_str(&format!(
            "{:<20} {:<8} {:<24} {}\n",
            entry.name,
            access_name(entry.access),
            params.join(", "),
            entry.summary
        ));
    }
    text
}

fn access_name(access: Access) -> &'static str {
    match access {
        Access::Read => "read",
        Access::Write => "write",
        Access::Control => "control",
        Access::Admin => "admin",
    }
}

fn no_app(running: &[Endpoint], surroundings: &Surroundings) -> Failure {
    if running.is_empty() {
        return app_failure("no_app", "no Olivine app is running");
    }
    let vaults: Vec<String> = running.iter().map(|endpoint| endpoint.vault.display().to_string()).collect();
    let wanted = surroundings.vault.clone().unwrap_or_else(|| surroundings.cwd.display().to_string());
    app_failure("no_app", format!("no Olivine app for {wanted}; running: {}", vaults.join(", ")))
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn holds(vault: &Path, cwd: &Path) -> bool {
    match (fs::canonicalize(vault), fs::canonicalize(cwd)) {
        (Ok(vault), Ok(cwd)) => cwd.starts_with(vault),
        _ => false,
    }
}

fn client_failure(err: ClientError) -> Failure {
    match err {
        ClientError::Api(api) => Failure::App { code: api.code.name(), message: api.message, needs: api.needs },
        other => app_failure("io", other.to_string()),
    }
}

fn io_failure(err: std::io::Error) -> Failure {
    app_failure("io", err.to_string())
}

fn wrong_use(message: impl Into<String>) -> Failure {
    Failure::Use(message.into())
}

fn app_failure(code: &'static str, message: impl Into<String>) -> Failure {
    Failure::App { code, message: message.into(), needs: None }
}

fn error_json(code: &str, message: &str, needs: Option<&str>) -> Value {
    let mut error = Map::new();
    error.insert("code".to_string(), Value::String(code.to_string()));
    error.insert("message".to_string(), Value::String(message.to_string()));
    if let Some(needs) = needs {
        error.insert("needs".to_string(), Value::String(needs.to_string()));
    }
    json!({ "error": error })
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

#[cfg(test)]
mod run_tests;

#[cfg(test)]
#[path = "skill_tests.rs"]
mod skill_tests;
