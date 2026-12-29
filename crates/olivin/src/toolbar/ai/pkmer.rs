//! Desktop PKMer authorization code login with a loopback redirect.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use sha2::{Digest, Sha256};

const AUTHORIZE: &str = "https://api.pkmer.cn/api/v1/oauth/authorize";
const TOKEN: &str = "https://api.pkmer.cn/api/v1/oauth/token";
const SERVICE: &str = "olivin-pkmer";
const ACCOUNT: &str = "access-token";
const ERROR: &str = "PKMer sign-in failed";
const MAX_CALLBACK: usize = 8192;
const MAX_RESPONSE: usize = 64 * 1024;

pub(crate) struct Login {
    listener: TcpListener,
    client_id: String,
    redirect: String,
    state: String,
    verifier: String,
}

fn random() -> Result<String, String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ERROR.to_owned())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(crate) fn begin() -> Result<(String, Login), String> {
    let client_id = std::env::var("OLIVIN_PKMER_CLIENT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Set OLIVIN_PKMER_CLIENT_ID to the desktop application client ID".to_owned())?;
    let port = match std::env::var("OLIVIN_PKMER_PORT") {
        Ok(value) => value
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| "Invalid PKMer callback port".to_owned())?,
        Err(std::env::VarError::NotPresent) => 49653,
        Err(_) => return Err("Invalid PKMer callback port".to_owned()),
    };
    let listener =
        TcpListener::bind(("127.0.0.1", port)).map_err(|_| "Cannot open the PKMer callback port".to_owned())?;
    listener.set_nonblocking(true).map_err(|_| ERROR.to_owned())?;
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let state = random()?;
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse(AUTHORIZE).map_err(|_| ERROR.to_owned())?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", &redirect)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    Ok((url.into(), Login { listener, client_id, redirect, state, verifier }))
}

fn callback_code(request: &str, state: &str) -> Result<String, String> {
    let mut parts = request.lines().next().unwrap_or_default().split_whitespace();
    if parts.next() != Some("GET") {
        return Err(ERROR.to_owned());
    }
    let target = parts.next().ok_or_else(|| ERROR.to_owned())?;
    if parts.next() != Some("HTTP/1.1") || parts.next().is_some() || !target.starts_with("/callback?") {
        return Err(ERROR.to_owned());
    }
    let url = Url::parse(&format!("http://127.0.0.1{target}")).map_err(|_| ERROR.to_owned())?;
    if url.path() != "/callback" || url.fragment().is_some() {
        return Err(ERROR.to_owned());
    }
    let mut code = None;
    let mut got_state = None;
    let mut names = std::collections::HashSet::new();
    for (name, value) in url.query_pairs() {
        if !names.insert(name.to_string()) {
            return Err(ERROR.to_owned());
        }
        match name.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => got_state = Some(value.into_owned()),
            "error" => return Err(ERROR.to_owned()),
            _ => {}
        }
    }
    if got_state.as_deref() != Some(state) {
        return Err(ERROR.to_owned());
    }
    code.filter(|s| !s.is_empty()).ok_or_else(|| ERROR.to_owned())
}

impl Login {
    pub(crate) fn finish(self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(180);
        let code = loop {
            if Instant::now() >= deadline {
                return Err("PKMer sign-in timed out".to_owned());
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_read_timeout(Some(Duration::from_secs(3))).map_err(|_| ERROR.to_owned())?;
                    stream.set_write_timeout(Some(Duration::from_secs(3))).map_err(|_| ERROR.to_owned())?;
                    let mut request = Vec::new();
                    let mut chunk = [0_u8; 1024];
                    while request.len() < MAX_CALLBACK && !request.ends_with(b"\r\n\r\n") {
                        let count = stream.read(&mut chunk).map_err(|_| ERROR.to_owned())?;
                        if count == 0 {
                            break;
                        }
                        let Some(received) = chunk.get(..count) else {
                            return Err(ERROR.to_owned());
                        };
                        request.extend_from_slice(received);
                    }
                    let parsed = if request.len() <= MAX_CALLBACK && request.ends_with(b"\r\n\r\n") {
                        std::str::from_utf8(&request).ok().and_then(|s| callback_code(s, &self.state).ok())
                    } else {
                        None
                    };
                    let body = if parsed.is_some() { "You can close this window." } else { "Sign-in failed." };
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    if let Some(code) = parsed {
                        break code;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50))
                }
                Err(_) => return Err(ERROR.to_owned()),
            }
        };
        let runtime =
            tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| ERROR.to_owned())?;
        let token = runtime.block_on(exchange(&self.client_id, &self.redirect, &self.verifier, &code))?;
        keyring::Entry::new(SERVICE, ACCOUNT)
            .and_then(|entry| entry.set_password(&token))
            .map_err(|_| "Cannot save PKMer credentials".to_owned())
    }
}

async fn exchange(client_id: &str, redirect: &str, verifier: &str, code: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .redirect_policy(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| ERROR.to_owned())?;
    let mut response = client
        .post(TOKEN)
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("redirect_uri", redirect),
            ("code_verifier", verifier),
            ("code", code),
        ])
        .send()
        .await
        .map_err(|_| ERROR.to_owned())?;
    if !response.status().is_success() || response.content_length().is_some_and(|size| size > MAX_RESPONSE as u64) {
        return Err(ERROR.to_owned());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ERROR.to_owned())? {
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE {
            return Err(ERROR.to_owned());
        }
        body.extend_from_slice(&chunk);
    }
    let value: serde_json::Value = serde_json::from_slice(&body).map_err(|_| ERROR.to_owned())?;
    value
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| ERROR.to_owned())
}

pub(crate) fn token() -> Option<String> {
    keyring::Entry::new(SERVICE, ACCOUNT).ok()?.get_password().ok().filter(|token| !token.is_empty())
}

pub(crate) fn logout() -> Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, ACCOUNT).map_err(|_| "Cannot remove PKMer credentials".to_owned())?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("Cannot remove PKMer credentials".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_requires_exact_path_and_single_matching_state_and_code() {
        assert_eq!(callback_code("GET /callback?code=abc&state=xyz HTTP/1.1\r\n\r\n", "xyz").unwrap(), "abc");
        for target in [
            "/callback?code=abc&state=bad",
            "/callback?code=abc&code=def&state=xyz",
            "/callback?code=abc&state=xyz&state=xyz",
            "/other?code=abc&state=xyz",
            "/callback?error=secret&state=xyz",
            "/callback?code=&state=xyz",
        ] {
            assert!(callback_code(&format!("GET {target} HTTP/1.1\r\n\r\n"), "xyz").is_err());
        }
    }

    #[test]
    fn random_values_are_url_safe_and_distinct() {
        let a = random().unwrap();
        let b = random().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(a.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'));
    }
}
