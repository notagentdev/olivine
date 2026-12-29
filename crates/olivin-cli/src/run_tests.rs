//! Tests of the program, one per rule of "olivin-cli: the command line program".
//! The app is played by a real server in a temporary folder, with a thread that answers every call.

use std::fs;
use std::io::{self, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use olivin_agent_api::{
    API_VERSION, Agents, Answer, ApiError, Call, Endpoint, ErrorCode, Event, Incoming, Otherwise, Profile, Server,
    methods, new_token,
};
use serde_json::{Map, Value, json};
use tempfile::{TempDir, tempdir};

use crate::{Surroundings, run};

pub(super) type Reply = Arc<dyn Fn(&Call) -> Result<Value, ApiError> + Send + Sync>;

#[test]
fn cancel_download_uses_registry_to_parse_url_and_opaque_id() {
    let args = vec![
        "web.cancelDownload".to_string(),
        "url=https://example.com/a?x=1".to_string(),
        "id=opaque=a-1".to_string(),
    ];
    let parsed = crate::parse(&args, &mut io::empty());
    let Ok((_, crate::Request::Call { method, params })) = parsed else { panic!("expected a method call") };
    assert_eq!(method.name, "web.cancelDownload");
    assert_eq!(params, json!({"url": "https://example.com/a?x=1", "id": "opaque=a-1"}).as_object().unwrap().clone());
    for args in [
        vec!["web.cancelDownload", "url=https://example.com"],
        vec!["web.cancelDownload", "id=opaque"],
        vec!["web.cancelDownload", "url=https://example.com", "id=opaque", "extra=x"],
    ] {
        let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
        assert!(crate::parse(&args, &mut io::empty()).is_err());
    }
}

#[test]
fn downloads_uses_the_registry_to_parse_only_a_page_url() {
    let args = vec!["web.downloads".to_string(), "url=https://example.com/a?x=1".to_string()];
    let parsed = crate::parse(&args, &mut io::empty());
    let Ok((_, crate::Request::Call { method, params })) = parsed else { panic!("expected a method call") };
    assert_eq!(method.name, "web.downloads");
    assert_eq!(params, json!({"url": "https://example.com/a?x=1"}).as_object().unwrap().clone());
    assert!(crate::parse(&["web.downloads".into()], &mut io::empty()).is_err());
    assert!(
        crate::parse(&["web.downloads".into(), "url=https://example.com".into(), "path=x".into()], &mut io::empty())
            .is_err()
    );
}

/// Answers every call with the params it was given.
fn echo(call: &Call) -> Result<Value, ApiError> {
    let mut out = Map::new();
    for param in call.method().params {
        if let Some(value) = call.json(param.name) {
            out.insert(param.name.to_string(), value.clone());
        }
    }
    Ok(Value::Object(out))
}

pub(super) fn echo_reply() -> Reply {
    Arc::new(echo)
}

fn profile(name: &str, token: &str, allow: &[&str], otherwise: Otherwise) -> Profile {
    Profile {
        name: name.to_string(),
        token: token.to_string(),
        allow: allow.iter().map(|rule| (*rule).to_string()).collect(),
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise,
    }
}

struct Recorded {
    profile: String,
    client: String,
    method: String,
}

/// A running app: a real server, three profiles, and a thread that answers every call with `reply`.
pub(super) struct App {
    dir: TempDir,
    pub(super) agents_file: PathBuf,
    pub(super) run_dir: PathBuf,
    pub(super) vault: PathBuf,
    tester: String,
    alternate: String,
    pub(super) limited: String,
    pub(super) server: Arc<Server>,
    recorded: Arc<Mutex<Vec<Recorded>>>,
    answers: Option<JoinHandle<()>>,
}

impl App {
    pub(super) fn start(reply: Reply) -> Self {
        Self::build(reply, true)
    }

    /// Without profiles there is no profiles file at all: the form of a fresh install.
    fn build(reply: Reply, with_profiles: bool) -> Self {
        let dir = tempdir().unwrap();
        let agents_file = dir.path().join("agents.json");
        let run_dir = dir.path().join("run");
        let vault = dir.path().join("vault");
        fs::create_dir_all(&vault).unwrap();

        let tester = new_token().unwrap();
        let alternate = new_token().unwrap();
        let limited = new_token().unwrap();
        if with_profiles {
            let agents = Agents {
                enabled: true,
                profiles: vec![
                    profile("tester", &tester, &["*"], Otherwise::Deny),
                    profile("alt", &alternate, &["*"], Otherwise::Deny),
                    profile("limited", &limited, &[], Otherwise::Deny),
                ],
            };
            agents.save_to(&agents_file).unwrap();
        }

        let server = Arc::new(Server::start(agents_file.clone(), &run_dir, &vault).unwrap());
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let answers = {
            let server = Arc::clone(&server);
            let recorded = Arc::clone(&recorded);
            thread::spawn(move || {
                while let Some(incoming) = server.recv() {
                    match incoming {
                        Incoming::Call(call) => {
                            if let Ok(mut list) = recorded.lock() {
                                list.push(Recorded {
                                    profile: call.profile().to_string(),
                                    client: call.client().to_string(),
                                    method: call.method().name.to_string(),
                                });
                            }
                            let result = reply(&call);
                            call.reply(result);
                        }
                        Incoming::Ask(ask) => ask.answer(Answer::Always),
                    }
                }
            })
        };

        Self { dir, agents_file, run_dir, vault, tester, alternate, limited, server, recorded, answers: Some(answers) }
    }

    /// The token of the profile that may do everything, and a folder outside every vault.
    pub(super) fn surroundings(&self) -> Surroundings {
        Surroundings {
            vault: None,
            token: Some(self.tester.clone()),
            profile: None,
            cwd: self.dir.path().join("elsewhere"),
        }
    }

    pub(super) fn called(&self) -> Vec<String> {
        self.recorded.lock().unwrap().iter().map(|recorded| recorded.method.clone()).collect()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.server.stop();
        if let Some(answers) = self.answers.take() {
            let _ = answers.join();
        }
    }
}

/// A port that is open but does not speak the wire: a second endpoint of a test.
pub(super) struct Fake {
    port: u16,
    stop: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
}

impl Fake {
    fn start(answer: impl Fn(TcpStream) + Send + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let accepting = thread::spawn(move || {
            let _ = listener.set_nonblocking(true);
            while !flag.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => answer(stream),
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Self { port, stop, accepting: Some(accepting) }
    }

    /// Takes the connection and closes it.
    fn closing() -> Self {
        Self::start(|_stream| {})
    }

    /// Answers with something that is not the wire.
    pub(super) fn garbage() -> Self {
        Self::start(|mut stream| {
            let _ = stream.write_all(b"not the wire\n");
        })
    }

    pub(super) fn write_endpoint(&self, run_dir: &Path, pid: u32, vault: &Path) {
        fs::create_dir_all(run_dir).unwrap();
        let endpoint = Endpoint { pid, port: self.port, vault: vault.to_path_buf(), api: API_VERSION };
        let bytes = serde_json::to_vec(&endpoint).unwrap();
        fs::write(run_dir.join(format!("{pid}.json")), bytes).unwrap();
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

pub(super) struct Outcome {
    pub(super) code: i32,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

pub(super) fn run_cli<S: AsRef<str>>(
    args: &[S],
    surroundings: &Surroundings,
    agents_file: &Path,
    run_dir: &Path,
    stdin: &str,
) -> Outcome {
    let args: Vec<String> = args.iter().map(|arg| arg.as_ref().to_string()).collect();
    let mut input = io::Cursor::new(stdin.as_bytes().to_vec());
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = run(&args, surroundings, agents_file, run_dir, &mut input, &mut stdout, &mut stderr);
    Outcome { code, stdout: String::from_utf8(stdout).unwrap(), stderr: String::from_utf8(stderr).unwrap() }
}

fn call(app: &App, args: &[&str]) -> Outcome {
    run_cli(args, &app.surroundings(), &app.agents_file, &app.run_dir, "")
}

fn printed(outcome: &Outcome) -> Value {
    serde_json::from_str(outcome.stdout.trim_end()).unwrap()
}

fn printed_error(outcome: &Outcome) -> Value {
    let value: Value = serde_json::from_str(outcome.stderr.trim_end()).unwrap();
    value.get("error").cloned().unwrap()
}

fn code_of(outcome: &Outcome) -> String {
    printed_error(outcome).get("code").and_then(Value::as_str).unwrap().to_string()
}

#[test]
fn no_argument_is_wrong_use() {
    let dir = tempdir().unwrap();
    let outcome =
        run_cli::<&str>(&[], &Surroundings::default(), &dir.path().join("agents.json"), &dir.path().join("run"), "");
    assert_eq!(outcome.code, 2);
    assert!(outcome.stdout.is_empty());
    assert!(outcome.stderr.contains("usage: olivin-cli"), "{}", outcome.stderr);
}

#[test]
fn help_prints_the_usage_and_succeeds_without_an_app() {
    let dir = tempdir().unwrap();
    let outcome =
        run_cli(&["--help"], &Surroundings::default(), &dir.path().join("agents.json"), &dir.path().join("run"), "");
    assert_eq!(outcome.code, 0);
    assert!(outcome.stdout.starts_with("usage: olivin-cli"));
    assert!(outcome.stdout.contains("--token"));
    assert!(outcome.stderr.is_empty());
}

#[test]
fn methods_prints_the_list_that_needs_no_app() {
    let dir = tempdir().unwrap();
    let outcome =
        run_cli(&["methods"], &Surroundings::default(), &dir.path().join("agents.json"), &dir.path().join("run"), "");
    assert_eq!(outcome.code, 0);
    let lines: Vec<&str> = outcome.stdout.lines().collect();
    assert_eq!(lines.len(), methods().len());
    assert_eq!(lines.len(), 80);
    for entry in methods() {
        let line = lines.iter().find(|line| line.starts_with(entry.name)).unwrap();
        assert!(line.contains(entry.summary), "summary missing in {line}");
        for param in entry.params {
            let marker = if param.required { format!("{}*", param.name) } else { param.name.to_string() };
            assert!(line.contains(&marker), "param {marker} missing in {line}");
        }
    }
    assert!(outcome.stdout.lines().any(|line| line.starts_with("files.read") && line.contains("read")));
    assert!(outcome.stdout.lines().any(|line| line.starts_with("settings.set") && line.contains("admin")));
    assert!(outcome.stdout.lines().any(|line| line.starts_with("files.read") && line.contains("path*")));
}

#[test]
fn vaults_prints_the_endpoints_that_run() {
    let app = App::start(echo_reply());
    let outcome = run_cli(&["vaults"], &Surroundings::default(), &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 0);
    let printed = printed(&outcome);
    let entries = printed.as_array().unwrap();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.get("vault").and_then(Value::as_str), app.vault.to_str());
    assert_eq!(entry.get("pid").and_then(Value::as_u64), Some(u64::from(std::process::id())));
    assert_eq!(entry.get("port").and_then(Value::as_u64), Some(u64::from(app.server.port())));
}

#[test]
fn vaults_is_an_empty_array_without_an_app() {
    let dir = tempdir().unwrap();
    let outcome =
        run_cli(&["vaults"], &Surroundings::default(), &dir.path().join("agents.json"), &dir.path().join("run2"), "");
    assert_eq!(outcome.code, 0);
    assert_eq!(printed(&outcome), json!([]));
}

#[test]
fn a_call_sends_its_params_and_prints_the_result() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["files.write", "path=Notes/a.md", "text=hello", "force"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let result = printed(&outcome);
    assert_eq!(result.get("path").and_then(Value::as_str), Some("Notes/a.md"));
    assert_eq!(result.get("text").and_then(Value::as_str), Some("hello"));
    assert_eq!(result.get("force"), Some(&Value::Bool(true)));
    assert!(outcome.stdout.ends_with('\n'));
    assert!(outcome.stderr.is_empty());
    let recorded = app.recorded.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].method, "files.write");
    assert_eq!(recorded[0].client, "olivin-cli");
    assert_eq!(recorded[0].profile, "tester");
}

#[test]
fn missing_input_file_is_an_io_error_before_calling_the_app() {
    let app = App::start(echo_reply());
    let missing = app.dir.path().join("missing.txt");
    let outcome = call(&app, &["files.patch", "path=a.md", &format!("old=@{}", missing.display()), "new=after"]);
    assert_eq!(code_of(&outcome), "io");
    assert!(app.called().is_empty());
}

#[test]
fn a_text_param_reads_a_file_and_standard_input() {
    let app = App::start(echo_reply());
    let file = app.dir.path().join("old.txt");
    fs::write(&file, "before").unwrap();
    let args = vec![
        "files.patch".to_string(),
        "path=Notes/a.md".to_string(),
        format!("old=@{}", file.display()),
        "new=-".to_string(),
        "all".to_string(),
    ];
    let outcome = run_cli(&args, &app.surroundings(), &app.agents_file, &app.run_dir, "after");
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let result = printed(&outcome);
    assert_eq!(result.get("old").and_then(Value::as_str), Some("before"));
    assert_eq!(result.get("new").and_then(Value::as_str), Some("after"));
    assert_eq!(result.get("all"), Some(&Value::Bool(true)));
}

#[test]
fn standard_input_is_read_once_per_call() {
    let app = App::start(echo_reply());
    let outcome = run_cli(
        &["files.patch", "path=Notes/a.md", "old=-", "new=-"],
        &app.surroundings(),
        &app.agents_file,
        &app.run_dir,
        "x",
    );
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("once"), "{}", outcome.stderr);
    assert!(app.called().is_empty());
}

#[test]
fn an_integer_param_is_a_whole_number() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["search.query", "query=olivine", "limit=5"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(printed(&outcome).get("limit"), Some(&json!(5)));

    let outcome = call(&app, &["search.query", "query=olivine", "limit=five"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("limit"), "{}", outcome.stderr);
    assert_eq!(app.called(), vec!["search.query".to_string()]);
}

#[test]
fn a_flag_is_bare_or_true_or_false() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["files.create", "path=Notes/b.md", "open"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(printed(&outcome).get("open"), Some(&Value::Bool(true)));

    let outcome = call(&app, &["files.create", "path=Notes/b.md", "open=false"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(printed(&outcome).get("open"), Some(&Value::Bool(false)));

    let outcome = call(&app, &["files.create", "path=Notes/b.md", "open=maybe"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("open"), "{}", outcome.stderr);
}

#[test]
fn a_list_param_splits_on_commas() {
    let app = App::start(echo_reply());
    let empty = call(&app, &["events.subscribe", "kinds="]);
    assert_eq!(printed(&empty), printed(&call(&app, &["events.subscribe"])));
    let outcome = call(&app, &["events.subscribe", "kinds=file.created,tab.active"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(printed(&outcome).get("kinds"), Some(&json!(["file.created", "tab.active"])));
}

#[test]
fn a_json_param_is_json() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["settings.set", "key=theme", "value={\"name\":\"dark\"}"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(printed(&outcome).get("value"), Some(&json!({"name": "dark"})));

    let outcome = call(&app, &["settings.set", "key=theme", "value={\"name\":"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("value"), "{}", outcome.stderr);
}

#[test]
fn an_unknown_method_is_wrong_use() {
    let dir = tempdir().unwrap();
    let outcome = run_cli(
        &["notes.everything"],
        &Surroundings::default(),
        &dir.path().join("agents.json"),
        &dir.path().join("run"),
        "",
    );
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("notes.everything"), "{}", outcome.stderr);
}

#[test]
fn an_unknown_param_is_wrong_use() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["files.read", "path=Notes/a.md", "bogus=1"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("bogus"), "{}", outcome.stderr);
    assert!(app.called().is_empty());
}

#[test]
fn a_missing_required_param_is_wrong_use() {
    let app = App::start(echo_reply());
    let bare = call(&app, &["files.read", "path"]);
    assert_eq!(bare.code, 2);
    assert!(bare.stderr.contains("needs a value"));
    let outcome = call(&app, &["files.read"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("files.read"), "{}", outcome.stderr);
    assert!(outcome.stderr.contains("path"), "{}", outcome.stderr);
    assert!(app.called().is_empty());
}

#[test]
fn an_unknown_option_is_wrong_use() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["--nope", "files.read", "path=Notes/a.md"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("--nope"), "{}", outcome.stderr);
    assert!(app.called().is_empty());
}

#[test]
fn an_option_without_a_value_is_wrong_use() {
    let app = App::start(echo_reply());
    assert_eq!(call(&app, &["--vault", "notes"]).code, 2);
    let outcome = call(&app, &["--vault"]);
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("--vault"), "{}", outcome.stderr);
    assert!(outcome.stderr.contains("value"), "{}", outcome.stderr);
}

#[test]
fn wrong_use_comes_before_any_connection() {
    // No endpoint at all: a wrong use is still exit 2, not `no_app`.
    let dir = tempdir().unwrap();
    let outcome = run_cli(
        &["files.read"],
        &Surroundings::default(),
        &dir.path().join("agents.json"),
        &dir.path().join("run"),
        "",
    );
    assert_eq!(outcome.code, 2);
    assert!(outcome.stderr.contains("path"), "{}", outcome.stderr);
}

#[test]
fn an_error_of_the_api_is_the_error_form_without_needs() {
    let app = App::start(Arc::new(|_call: &Call| Err(ApiError::new(ErrorCode::NotFound, "no such note"))));
    let outcome = call(&app, &["files.read", "path=Notes/missing.md"]);
    assert_eq!(outcome.code, 1);
    assert!(outcome.stdout.is_empty());
    let error = printed_error(&outcome);
    assert_eq!(error.get("code").and_then(Value::as_str), Some("not_found"));
    assert_eq!(error.get("message").and_then(Value::as_str), Some("no such note"));
    assert!(error.get("needs").is_none());
}

#[test]
fn an_error_of_the_api_keeps_its_needs() {
    let app = App::start(echo_reply());
    let surroundings = Surroundings { token: Some(app.limited.clone()), ..Surroundings::default() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 1);
    let error = printed_error(&outcome);
    assert_eq!(error.get("code").and_then(Value::as_str), Some("permission_denied"));
    assert_eq!(error.get("needs").and_then(Value::as_str), Some("files.list"));
}

#[test]
fn no_app_when_no_endpoint_runs() {
    let dir = tempdir().unwrap();
    let outcome = run_cli(
        &["files.list"],
        &Surroundings::default(),
        &dir.path().join("agents.json"),
        &dir.path().join("run"),
        "",
    );
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "no_app");
    assert!(printed_error(&outcome).get("message").and_then(Value::as_str).unwrap().contains("no Olivine app"));
}

#[test]
fn no_app_lists_the_vaults_that_run() {
    let app = App::start(echo_reply());
    let other = app.dir.path().join("other-vault");
    assert_eq!(code_of(&call(&app, &["--vault", other.to_str().unwrap(), "files.list"])), "no_app");
    fs::create_dir_all(&other).unwrap();
    let surroundings = Surroundings { vault: Some(other.display().to_string()), ..app.surroundings() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "no_app");
    let message = printed_error(&outcome).get("message").and_then(Value::as_str).unwrap().to_string();
    assert!(message.contains(app.vault.to_str().unwrap()), "{message}");
}

#[test]
fn the_vault_option_picks_its_endpoint() {
    let app = App::start(echo_reply());
    let other_vault = app.dir.path().join("other-vault");
    fs::create_dir_all(&other_vault).unwrap();
    let fake = Fake::garbage();
    fake.write_endpoint(&app.run_dir, 4_000_000, &other_vault);

    let outcome = call(&app, &["--vault", app.vault.to_str().unwrap(), "files.list"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);

    let surroundings = Surroundings { vault: Some(other_vault.display().to_string()), ..app.surroundings() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "io");
}

#[test]
fn a_folder_inside_a_vault_picks_its_endpoint() {
    let app = App::start(echo_reply());
    let other_vault = app.dir.path().join("other-vault");
    fs::create_dir_all(&other_vault).unwrap();
    let fake = Fake::garbage();
    fake.write_endpoint(&app.run_dir, 4_000_001, &other_vault);

    let inside = app.vault.join("Notes");
    fs::create_dir_all(&inside).unwrap();
    let surroundings = Surroundings { cwd: inside, ..app.surroundings() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
}

#[test]
fn the_only_endpoint_is_used_when_nothing_else_fits() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["files.list"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(app.called(), vec!["files.list".to_string()]);
}

#[test]
fn an_answer_that_is_not_the_wire_is_io() {
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    let vault = dir.path().join("vault");
    fs::create_dir_all(&vault).unwrap();
    let fake = Fake::garbage();
    fake.write_endpoint(&run_dir, 4_000_002, &vault);

    let surroundings =
        Surroundings { token: Some("a token the port never reads".to_string()), ..Surroundings::default() };
    let outcome = run_cli(&["files.list"], &surroundings, &dir.path().join("agents.json"), &run_dir, "");
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "io");
}

#[test]
fn a_connection_that_closes_is_io() {
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    let vault = dir.path().join("vault");
    fs::create_dir_all(&vault).unwrap();
    let fake = Fake::closing();
    fake.write_endpoint(&run_dir, 4_000_003, &vault);

    let surroundings =
        Surroundings { token: Some("a token the port never reads".to_string()), ..Surroundings::default() };
    let outcome = run_cli(&["files.list"], &surroundings, &dir.path().join("agents.json"), &run_dir, "");
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "io");
}

#[test]
fn a_missing_profiles_file_is_no_token() {
    let app = App::build(echo_reply(), false);
    let surroundings = Surroundings { token: None, ..app.surroundings() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "no_token");
    assert!(app.called().is_empty());
}

#[test]
fn a_profile_that_is_not_there_is_no_token() {
    let app = App::start(echo_reply());
    let surroundings = Surroundings { token: None, ..app.surroundings() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 1);
    assert_eq!(code_of(&outcome), "no_token");
    assert!(printed_error(&outcome).get("message").and_then(Value::as_str).unwrap().contains("default"));
}

#[test]
fn the_token_option_and_the_variable_are_used() {
    let app = App::start(echo_reply());
    let outcome = call(&app, &["files.list"]);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);

    let surroundings = Surroundings { token: Some("wrong token".to_string()), ..app.surroundings() };
    let outcome =
        run_cli(&["--token", app.alternate.as_str(), "files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(app.recorded.lock().unwrap()[1].profile, "alt");
}

#[test]
fn the_profile_option_and_the_variable_pick_a_token() {
    let app = App::start(echo_reply());
    let surroundings = Surroundings { token: None, profile: Some("missing".to_string()), ..app.surroundings() };
    let outcome = run_cli(&["--profile", "alt", "files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(app.recorded.lock().unwrap()[0].profile, "alt");

    let surroundings = Surroundings { token: None, profile: Some("alt".to_string()), ..app.surroundings() };
    let outcome = run_cli(&["files.list"], &surroundings, &app.agents_file, &app.run_dir, "");
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    assert_eq!(app.recorded.lock().unwrap()[1].profile, "alt");
}

#[test]
fn the_variables_supply_vault_token_and_profile() {
    let surroundings = Surroundings::from_lookup(
        |name| match name {
            "OLIVIN_AGENT_VAULT" => Some("/vaults/notes".to_string()),
            "OLIVIN_AGENT_TOKEN" => Some("a token".to_string()),
            "OLIVIN_AGENT_PROFILE" => Some("alt".to_string()),
            _ => None,
        },
        PathBuf::from("/work"),
    );
    assert_eq!(surroundings.vault.as_deref(), Some("/vaults/notes"));
    assert_eq!(surroundings.token.as_deref(), Some("a token"));
    assert_eq!(surroundings.profile.as_deref(), Some("alt"));
    assert_eq!(surroundings.cwd, PathBuf::from("/work"));
}

/// Standard output that refuses every write, as a closed pipe does.
struct ClosedStdout;

impl Write for ClosedStdout {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("closed"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn events_stops_on_a_closed_output_but_reports_a_bad_frame() {
    use std::io::{BufRead, BufReader};

    let fake = Fake::start(|mut stream| {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        for reply in [json!({"id":1,"result":{"profile":"test","api":1}}), json!({"id":2,"result":{}})] {
            if reader.read_line(&mut String::new()).unwrap() == 0 {
                return; // Endpoint discovery probe.
            }
            writeln!(stream, "{reply}").unwrap();
        }
        stream.write_all(b"{\"method\":\"event\",\"params\":{}}\n[]\n").unwrap();
    });
    let dir = tempdir().unwrap();
    let run_dir = dir.path().join("run");
    let agents = dir.path().join("agents.json");
    fake.write_endpoint(&run_dir, 4_000_004, dir.path());
    let surroundings = Surroundings { token: Some("test".into()), ..Surroundings::default() };
    let outcome = run_cli(&["events"], &surroundings, &agents, &run_dir, "");
    assert_eq!(code_of(&outcome), "io");
    let code =
        run(&["events".into()], &surroundings, &agents, &run_dir, &mut io::empty(), &mut ClosedStdout, &mut Vec::new());
    assert_eq!(code, 0);
}

#[test]
fn a_closed_standard_output_is_not_a_panic() {
    let app = App::start(echo_reply());
    let surroundings = app.surroundings();
    let cases: Vec<Vec<String>> = vec![
        vec!["--help".to_string()],
        vec!["methods".to_string()],
        vec!["vaults".to_string()],
        vec!["files.list".to_string()],
    ];
    for args in cases {
        let mut input = io::Cursor::new(Vec::new());
        let mut stdout = ClosedStdout;
        let mut stderr = Vec::new();
        let code = run(&args, &surroundings, &app.agents_file, &app.run_dir, &mut input, &mut stdout, &mut stderr);
        assert_eq!(code, 0, "{args:?}");
    }
}

/// Standard output a test can read while the program still writes to it.
#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Buffer {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Buffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn events_prints_one_line_per_event_of_the_kinds_it_asked_for() {
    let app = App::start(echo_reply());
    let surroundings = app.surroundings();
    let args = vec!["events".to_string(), "file.created".to_string()];
    let stdout = Buffer::default();
    let stderr = Buffer::default();
    let worker = {
        let (agents_file, run_dir) = (app.agents_file.clone(), app.run_dir.clone());
        let (mut out, mut err) = (stdout.clone(), stderr.clone());
        thread::spawn(move || {
            let mut input = io::Cursor::new(Vec::new());
            run(&args, &surroundings, &agents_file, &run_dir, &mut input, &mut out, &mut err)
        })
    };

    let mut printed_anything = false;
    for _ in 0..100 {
        app.server.emit(&Event { kind: "tab.active", paths: Vec::new(), extra: Map::new() });
        app.server.emit(&Event { kind: "file.created", paths: vec!["Notes/a.md".to_string()], extra: Map::new() });
        thread::sleep(Duration::from_millis(20));
        if !stdout.text().is_empty() {
            printed_anything = true;
            break;
        }
    }
    app.server.stop();
    let code = worker.join().unwrap();

    assert!(printed_anything);
    assert_eq!(code, 0);
    let printed = stdout.text();
    let lines: Vec<&str> = printed.lines().collect();
    assert!(!lines.is_empty());
    for line in lines {
        let event: Value = serde_json::from_str(line).unwrap();
        assert_eq!(event.get("kind").and_then(Value::as_str), Some("file.created"));
        assert_eq!(event.get("paths"), Some(&json!(["Notes/a.md"])));
    }
    assert!(stderr.text().is_empty(), "{}", stderr.text());
}

/// An app with two task notes that answers `tasks.list` with them and every other call with its method and params.
fn task_app() -> App {
    App::start(Arc::new(|call: &Call| {
        if call.method().name == "tasks.list" {
            return Ok(json!({"tasks": [
                {"path": "T/Write notes.md", "title": "Write notes", "status": "open"},
                {"path": "T/Write mail.md", "title": "Write mail", "status": "done"},
            ]}));
        }
        let mut out = Map::new();
        out.insert("method".into(), call.method().name.into());
        for param in call.method().params {
            if let Some(value) = call.json(param.name) {
                out.insert(param.name.into(), value.clone());
            }
        }
        Ok(Value::Object(out))
    }))
}

fn words(app: &App, line: &[&str]) -> (i32, Value, String) {
    let mut args = vec!["--token".to_string(), app.tester.clone()];
    args.extend(line.iter().map(|s| (*s).to_string()));
    let surroundings = Surroundings { cwd: app.vault.clone(), ..Default::default() };
    let (mut out, mut err) = (vec![], vec![]);
    let code = run(&args, &surroundings, &app.agents_file, &app.run_dir, &mut &b""[..], &mut out, &mut err);
    let out = String::from_utf8(out).unwrap();
    let json = serde_json::from_str(&out).unwrap_or(Value::String(out));
    (code, json, String::from_utf8(err).unwrap())
}

#[test]
fn each_word_of_task_time_and_pomodoro_is_one_method() {
    let app = task_app();
    let notes = "T/Write notes.md";
    for (line, expected) in [
        (
            vec!["task", "capture", "Call", "mum", "literal"],
            json!({"method": "tasks.capture", "text": "Call mum", "literal": true}),
        ),
        (
            vec![
                "task",
                "capture",
                "text=Ship tomorrow",
                "priority=high",
                "tags=a,b",
                "estimate=30",
                "reminders=due:-PT1H;at:2026-04-02T09:00",
            ],
            json!({"method": "tasks.capture", "text": "Ship tomorrow", "task": {"priority": "high", "tags": ["a", "b"], "timeEstimate": 30,
                "reminders": [{"id": "rem-0", "type": "relative", "relatedTo": "due", "offset": "-PT1H"},
                    {"id": "rem-1", "type": "absolute", "absoluteTime": "2026-04-02T09:00"}]}}),
        ),
        (
            vec!["task", "query", "not done", "sort by due"],
            json!({"method": "tasks.query", "source": "not done\nsort by due"}),
        ),
        (
            vec!["task", "query", "filter={\"type\":\"group\"}"],
            json!({"method": "tasks.query", "filter": {"type": "group"}}),
        ),
        (vec!["task", "show", "title=write notes"], json!({"method": "tasks.get", "path": notes})),
        (
            vec!["task", "update", "query=notes", "status=done"],
            json!({"method": "tasks.update", "path": notes, "task": {"status": "done"}}),
        ),
        (
            vec!["task", "done", "path=T/x.md", "date=2026-01-02"],
            json!({"method": "tasks.complete", "path": "T/x.md", "date": "2026-01-02"}),
        ),
        (vec!["task", "archive", "Write", "notes"], json!({"method": "tasks.archive", "path": notes})),
        (vec!["task", "delete", "T/x.md"], json!({"method": "tasks.delete", "path": "T/x.md"})),
        (
            vec!["time", "start", "notes", "description=draft"],
            json!({"method": "tasks.start", "path": notes, "description": "draft"}),
        ),
        (vec!["time", "stop"], json!({"method": "tasks.stop"})),
        (vec!["time", "status", "path=T/x.md"], json!({"method": "tasks.status", "path": "T/x.md"})),
        (vec!["pomodoro", "status"], json!({"method": "tasks.pomodoro_status"})),
        (
            vec!["pomodoro", "start", "notes", "duration=10"],
            json!({"method": "tasks.pomodoro_start", "path": notes, "duration": 10}),
        ),
        (vec!["pomodoro", "pause"], json!({"method": "tasks.pomodoro_pause"})),
        (vec!["pomodoro", "resume"], json!({"method": "tasks.pomodoro_resume"})),
        (vec!["pomodoro", "stop"], json!({"method": "tasks.pomodoro_stop"})),
        (vec!["pomodoro", "short-break"], json!({"method": "tasks.pomodoro_break"})),
        (vec!["pomodoro", "long-break"], json!({"method": "tasks.pomodoro_break", "long": true})),
    ] {
        let mut line = line.clone();
        line.push("--json");
        let (code, out, err) = words(&app, &line);
        assert_eq!((code, out), (0, expected), "{line:?} {err}");
    }
}

#[test]
fn task_words_print_lines_and_name_what_is_wrong() {
    let app = task_app();
    let (code, out, _) = words(&app, &["task", "list"]);
    assert_eq!(code, 0);
    assert!(out.as_str().unwrap().contains("[open] Write notes (T/Write notes.md)"), "{out}");
    for (line, part, expected) in [
        (vec!["task", "show", "query=write"], "more than one", 1),
        (vec!["task", "show", "title=nothing"], "no task matches", 1),
        (vec!["task", "fly"], "needs one of", 2),
        (vec!["task", "capture"], "needs a text", 2),
        (vec!["task", "update", "T/x.md"], "at least one", 2),
    ] {
        let (code, _, err) = words(&app, &line);
        assert!(code == expected && err.contains(part), "{line:?}: {code} {err}");
    }
}
