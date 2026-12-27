//! When Git asks for a name, a password or a passphrase, the app asks the user. Git starts the program named in
//! `GIT_ASKPASS` or `SSH_ASKPASS` with the question; the app names itself there, and that second process hands the
//! question over a local socket to the app that runs Git, and the answer back to Git. Nothing of it is written to disk.

use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use super::{Git, GitError, error};

/// The variable that tells a started program that it is the password helper, and where the app listens.
pub const ASKPASS: &str = "OLIVIN_ASKPASS";

/// What a question wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskKind {
    /// A user name, or a yes or no: shown as it is typed.
    Name,
    /// A password or a passphrase: never shown.
    Secret,
}

/// A name and a password for an address, for Git's credential helper.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential {
    pub url: String,
    pub username: String,
    pub password: String,
}

/// The password is never printed, not even in a log of the app.
impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credential").field("url", &self.url).field("username", &self.username).finish_non_exhaustive()
    }
}

/// One question of Git, waiting for its answer.
pub struct Ask {
    pub prompt: String,
    pub kind: AskKind,
    stream: TcpStream,
}

impl fmt::Debug for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask").field("prompt", &self.prompt).field("kind", &self.kind).finish()
    }
}

impl Ask {
    /// The address in the question, `https://me@host` of `Password for 'https://me@host': `.
    pub fn url(&self) -> Option<&str> {
        let (_, rest) = self.prompt.split_once('\'')?;
        rest.split_once('\'').map(|(url, _)| url)
    }

    /// Hands the answer to Git; `None` cancels, and Git fails as without a password.
    pub fn answer(mut self, answer: Option<&str>) {
        if let Some(answer) = answer {
            let _ = writeln!(self.stream, "{answer}");
        }
    }
}

/// What kind of answer a question of Git or SSH wants.
fn kind_of(prompt: &str) -> AskKind {
    let lower = prompt.to_lowercase();
    if lower.starts_with("username") || lower.contains("(yes/no") { AskKind::Name } else { AskKind::Secret }
}

/// The socket the app listens on while Git runs.
pub struct AskServer {
    listener: TcpListener,
    /// The secret a helper must send first, so no other program can answer for Git.
    token: String,
}

impl AskServer {
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let random = || format!("{:016x}", RandomState::new().hash_one(std::time::SystemTime::now()));
        Ok(Self { listener, token: format!("{}{}", random(), random()) })
    }

    /// The environment of a run of Git that asks through this server, with `program` as the helper.
    pub fn env(&self, program: &Path) -> io::Result<Vec<(String, String)>> {
        let address = format!("{} {}", self.listener.local_addr()?, self.token);
        Ok(askpass_env(program, &address))
    }

    /// The next question, if a helper is waiting; never blocks for long.
    pub fn next(&self) -> Option<Ask> {
        let (stream, _) = self.listener.accept().ok()?;
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut reader = BufReader::new(stream.try_clone().ok()?);
        let mut token = String::new();
        reader.read_line(&mut token).ok()?;
        if token.trim_end() != self.token {
            return None;
        }
        let mut prompt = String::new();
        reader.read_line(&mut prompt).ok()?;
        let prompt = prompt.trim_end().to_owned();
        Some(Ask { kind: kind_of(&prompt), prompt, stream })
    }
}

/// The variables that make Git and SSH ask `program`, which finds the app at `address`.
pub fn askpass_env(program: &Path, address: &str) -> Vec<(String, String)> {
    let program = program.to_string_lossy().into_owned();
    vec![
        ("GIT_ASKPASS".to_owned(), program.clone()),
        ("SSH_ASKPASS".to_owned(), program),
        ("SSH_ASKPASS_REQUIRE".to_owned(), "force".to_owned()),
        (ASKPASS.to_owned(), address.to_owned()),
    ]
}

/// The helper's side: hands `prompt` to the app at `address` (the value of [`ASKPASS`]) and gives its answer, or `None`
/// when the user cancelled.
pub fn askpass_client(address: &str, prompt: &str) -> Option<String> {
    let (socket, token) = address.split_once(' ')?;
    let mut stream = TcpStream::connect(socket).ok()?;
    let prompt = prompt.replace(['\n', '\r'], " ");
    writeln!(stream, "{token}\n{prompt}").ok()?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).ok()?;
    let answer = answer.strip_suffix('\n')?;
    Some(answer.strip_suffix('\r').unwrap_or(answer).to_owned())
}

impl Git {
    /// Hands a credential to Git's credential helpers (`approve`), or tells them to forget it.
    pub fn credential(&self, credential: &Credential, approve: bool) -> Result<(), GitError> {
        let Credential { url, username, password } = credential;
        let input = format!("url={url}\nusername={username}\npassword={password}\n\n");
        // Without a helper `approve` succeeds and keeps nothing.
        if approve
            && !self
                .run(&["config", "--get-urlmatch", "credential.helper", url])?
                .stdout
                .iter()
                .any(|byte| !byte.is_ascii_whitespace())
        {
            return Err(GitError::Failed("Git has no credential helper".to_owned()));
        }
        let action = if approve { "approve" } else { "reject" };
        let output = self.run_input(&["credential", action], input.as_bytes())?;
        if output.status.success() { Ok(()) } else { Err(error(&output)) }
    }
}
