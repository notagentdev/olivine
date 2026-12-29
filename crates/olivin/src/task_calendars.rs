//! Calendars of Google and Microsoft with the user's own OAuth client (F50, H08 to H11): sign-in in the browser with a
//! loopback answer, PKCE and `state`; calendars and events; task and time block events; a queue for what could not be
//! sent. Tokens and client secrets lie in the credential store only, and no error text holds anything a server or the
//! browser sent besides a status or an OAuth error code.
//!
//! This file is the part without the window; `glue` below ties it to the workspace.
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use base64::Engine as _;
use chrono::{DateTime, NaiveDate, SecondsFormat, TimeDelta, Utc};
use gpui::Global;
use reqwest::{Client, Method, RequestBuilder, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::webhooks::Secrets;

#[path = "task_calendars_glue.rs"]
mod glue;
pub(crate) use glue::CalendarState;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Provider {
    #[default]
    Google,
    Microsoft,
}

impl Provider {
    pub const ALL: [Self; 2] = [Self::Google, Self::Microsoft];
    pub fn key(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Microsoft => "microsoft",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft => "Microsoft",
        }
    }
    pub fn tokens_entry(self) -> String {
        format!("{}:tokens", self.key())
    }
    pub fn secret_entry(self) -> String {
        format!("{}:secret", self.key())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Endpoints {
    pub auth: String,
    pub token: String,
    /// Where a token is revoked; Microsoft has no such address for an app.
    pub revoke: Option<String>,
    pub api: String,
}

/// The addresses of both providers; a test puts loopback servers here.
#[derive(Clone, Debug)]
pub(crate) struct Services {
    pub google: Endpoints,
    pub microsoft: Endpoints,
}

impl Global for Services {}

impl Default for Services {
    fn default() -> Self {
        let microsoft = "https://login.microsoftonline.com/common/oauth2/v2.0";
        Self {
            google: Endpoints {
                auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
                token: "https://oauth2.googleapis.com/token".into(),
                revoke: Some("https://oauth2.googleapis.com/revoke".into()),
                api: "https://www.googleapis.com/calendar/v3".into(),
            },
            microsoft: Endpoints {
                auth: format!("{microsoft}/authorize"),
                token: format!("{microsoft}/token"),
                revoke: None,
                api: "https://graph.microsoft.com/v1.0".into(),
            },
        }
    }
}

impl Services {
    pub fn of(&self, provider: Provider) -> &Endpoints {
        match provider {
            Provider::Google => &self.google,
            Provider::Microsoft => &self.microsoft,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Tokens {
    pub access: String,
    pub refresh: String,
    pub expires: DateTime<Utc>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    /// Not reached, or overloaded: the change stays in the queue.
    Offline(String),
    /// The token is gone or revoked: the user signs in again.
    SignIn(String),
    /// Changed there since it was read (HTTP 412).
    Conflict,
    /// Not there (404 or 410).
    Gone,
    Refused(String),
}

impl Error {
    pub fn text(&self) -> String {
        match self {
            Self::Offline(m) | Self::SignIn(m) | Self::Refused(m) => m.clone(),
            Self::Conflict => "The event changed on the server".into(),
            Self::Gone => "The event is gone".into(),
        }
    }
}

fn http_client() -> Result<Client, Error> {
    Client::builder()
        .read_timeout(Duration::from_secs(30))
        .redirect_policy(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Offline("Cannot start the calendar client".into()))
}

fn random_hex(words: usize) -> String {
    (0..words).map(|_| format!("{:032x}", fastrand::u128(..))).collect()
}

/// The `code` of the browser's redirect, or why there is none. `state` has to be the one that was sent.
pub(crate) fn redirect_code(target: &str, state: &str) -> Result<String, String> {
    let url = Url::parse(&format!("http://localhost{target}")).map_err(|_| "Invalid sign-in answer")?;
    let get = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
    if get("state").as_deref() != Some(state) {
        return Err("The sign-in answer does not belong to this sign-in".into());
    }
    if let Some(error) = get("error") {
        let error: String = error.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        return Err(format!("The sign-in was refused: {error}"));
    }
    get("code").filter(|c| !c.is_empty()).ok_or_else(|| "The sign-in answer has no code".into())
}

/// Waits for the browser on the loopback until `cancel` is set. Requests for other paths (a favicon) are passed over.
fn redirect(listener: &TcpListener, cancel: &AtomicBool) -> Result<(TcpStream, String), String> {
    listener.set_nonblocking(true).map_err(|_| "Cannot listen for the sign-in")?;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("Sign-in stopped".into());
        }
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if stream.set_nonblocking(false).and_then(|()| stream.set_read_timeout(Some(Duration::from_secs(10)))).is_err()
        {
            continue;
        }
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        let Some(target) = line.split_whitespace().nth(1).filter(|t| t.starts_with("/?")) else {
            let mut out = &stream;
            drop(out.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
            continue;
        };
        let target = target.to_owned();
        return Ok((stream, target));
    }
}

fn answer_browser(stream: &TcpStream, text: &str) {
    let body = format!("<!doctype html><meta charset=utf-8><title>Olivine</title><p>{text}</p>");
    let mut out = stream;
    // The browser may be gone.
    drop(write!(
        out,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    error: Option<String>,
}

async fn token_request(url: &str, form: &[(&str, &str)], old_refresh: &str) -> Result<Tokens, Error> {
    let response = http_client()?
        .post(url)
        .form(form)
        .send()
        .await
        .map_err(|_| Error::Offline("Cannot reach the sign-in service".into()))?;
    let status = response.status();
    let text = response.text().await.map_err(|_| Error::Offline("Cannot read the sign-in answer".into()))?;
    let answer: Option<TokenAnswer> = serde_json::from_str(&text).ok();
    if !status.is_success() {
        let code = answer.and_then(|a| a.error).unwrap_or_default();
        let code: String = code.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(Error::Offline(format!("Sign-in service HTTP {status}")));
        }
        return Err(Error::SignIn(format!("Sign in again ({status} {code})")));
    }
    let answer = answer.ok_or_else(|| Error::Refused("Invalid sign-in answer".into()))?;
    let access = answer.access_token.ok_or_else(|| Error::Refused("The sign-in answer has no token".into()))?;
    let refresh = answer.refresh_token.unwrap_or_else(|| old_refresh.into());
    let expires = Utc::now() + TimeDelta::seconds(answer.expires_in.unwrap_or(3600).clamp(0, 366 * 86_400));
    Ok(Tokens { access, refresh, expires })
}

pub(crate) struct OAuthClient {
    pub id: String,
    pub secret: String,
}

impl OAuthClient {
    fn form<'a>(&'a self, rest: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        let mut form = vec![("client_id", self.id.as_str())];
        if !self.secret.is_empty() {
            form.push(("client_secret", self.secret.as_str()));
        }
        form.extend_from_slice(rest);
        form
    }
}

/// The whole sign-in: `open` shows the address in the browser, which comes back to the loopback.
pub(crate) fn sign_in(
    provider: Provider,
    endpoints: &Endpoints,
    client: &OAuthClient,
    cancel: &AtomicBool,
    open: impl FnOnce(String),
) -> Result<Tokens, String> {
    if client.id.is_empty() {
        return Err(format!("Enter the client id of your {} app first", provider.name()));
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "Cannot listen for the sign-in")?;
    let port = listener.local_addr().map_err(|_| "Cannot listen for the sign-in")?.port();
    let redirect_uri = match provider {
        Provider::Google => format!("http://127.0.0.1:{port}"),
        // Microsoft takes any port of the registered `http://localhost`.
        Provider::Microsoft => format!("http://localhost:{port}"),
    };
    let (state, verifier) = (random_hex(1), random_hex(3));
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let scope = match provider {
        Provider::Google => "https://www.googleapis.com/auth/calendar",
        Provider::Microsoft => "offline_access User.Read Calendars.ReadWrite",
    };
    let mut url = Url::parse(&endpoints.auth).map_err(|_| "Invalid sign-in address")?;
    url.query_pairs_mut()
        .append_pair("client_id", &client.id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", scope)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    if provider == Provider::Google {
        url.query_pairs_mut().append_pair("access_type", "offline").append_pair("prompt", "consent");
    }
    open(url.into());
    let (stream, target) = redirect(&listener, cancel)?;
    let code = match redirect_code(&target, &state) {
        Ok(code) => code,
        Err(e) => {
            answer_browser(&stream, &e);
            return Err(e);
        }
    };
    let form = client.form(&[
        ("code", &code),
        ("code_verifier", &verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", &redirect_uri),
    ]);
    let result = runtime()?.block_on(token_request(&endpoints.token, &form, "")).map_err(|e| e.text());
    let message = match &result {
        Ok(_) => "Signed in. You can close this page.",
        Err(e) => e,
    };
    answer_browser(&stream, message);
    result
}

pub(crate) fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start the calendar client".into())
}

/// One calendar of an account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Calendar {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub writable: bool,
    pub chosen: bool,
}

/// What an event says, in the terms both providers share.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct EventData {
    pub title: String,
    pub description: String,
    pub location: String,
    pub start: DateTime<Utc>,
    /// For an all-day event: the midnight after its last day.
    pub end: DateTime<Utc>,
    pub all_day: bool,
    /// Shown as free time (else busy).
    pub free: bool,
    /// Minutes before the start; `None`: the calendar's own.
    pub reminders: Option<Vec<u32>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RemoteEvent {
    pub id: String,
    pub etag: String,
    /// The id of the series this is one event of.
    pub series: Option<String>,
    pub url: String,
    pub data: EventData,
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn midnight(day: NaiveDate) -> DateTime<Utc> {
    day.and_time(chrono::NaiveTime::MIN).and_utc()
}

/// The body of a new or changed event.
pub(crate) fn event_body(provider: Provider, data: &EventData) -> Value {
    let date = |at: DateTime<Utc>| at.date_naive().to_string();
    match provider {
        Provider::Google => {
            // A patch merges objects, so the field of the other kind is cleared.
            let at = |t: DateTime<Utc>| {
                if data.all_day {
                    json!({"date": date(t), "dateTime": null})
                } else {
                    json!({"dateTime": stamp(t), "date": null})
                }
            };
            let mut body = json!({"summary": data.title, "description": data.description, "location": data.location,
                "start": at(data.start), "end": at(data.end),
                "transparency": if data.free { "transparent" } else { "opaque" }});
            let reminders = match &data.reminders {
                Some(minutes) => json!({"useDefault": false,
                    "overrides": minutes.iter().map(|m| json!({"method": "popup", "minutes": m})).collect::<Vec<_>>()}),
                None => json!({"useDefault": true}),
            };
            if let Some(map) = body.as_object_mut() {
                map.insert("reminders".into(), reminders);
            }
            body
        }
        Provider::Microsoft => {
            let at =
                |t: DateTime<Utc>| json!({"dateTime": t.format("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC"});
            let mut body = json!({"subject": data.title, "body": {"contentType": "text", "content": data.description},
                "location": {"displayName": data.location}, "start": at(data.start), "end": at(data.end),
                "isAllDay": data.all_day, "showAs": if data.free { "free" } else { "busy" }});
            // Graph has one reminder for an event: the one that comes first.
            if let (Some(minutes), Some(map)) = (&data.reminders, body.as_object_mut()) {
                let first = minutes.iter().max();
                map.insert("isReminderOn".into(), first.is_some().into());
                if let Some(first) = first {
                    map.insert("reminderMinutesBeforeStart".into(), (*first).into());
                }
            }
            body
        }
    }
}

/// An event of an answer; `None` for a cancelled or unreadable one.
pub(crate) fn event_of(provider: Provider, v: &Value) -> Option<RemoteEvent> {
    let text = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or_default().to_owned();
    let id = v.get("id")?.as_str()?.to_owned();
    let mut data = EventData::default();
    let (etag, series, url);
    match provider {
        Provider::Google => {
            if text("/status") == "cancelled" {
                return None;
            }
            let time = |key: &str| {
                let at = v.get(key)?;
                if let Some(day) = at.get("date").and_then(Value::as_str) {
                    return Some((midnight(day.parse().ok()?), true));
                }
                Some((at.get("dateTime")?.as_str()?.parse().ok()?, false))
            };
            (data.start, data.all_day) = time("start")?;
            data.end = time("end")?.0;
            data.title = text("/summary");
            data.description = text("/description");
            data.location = text("/location");
            data.free = text("/transparency") == "transparent";
            etag = text("/etag");
            series = v.get("recurringEventId").and_then(Value::as_str).map(str::to_owned);
            url = text("/htmlLink");
        }
        Provider::Microsoft => {
            if v.get("isCancelled").and_then(Value::as_bool) == Some(true) {
                return None;
            }
            let time = |key: &str| {
                let raw = v.pointer(&format!("/{key}/dateTime"))?.as_str()?;
                // Graph answers in UTC (the request asks for it), without a zone.
                chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|t| t.and_utc())
            };
            data.start = time("start")?;
            data.end = time("end")?;
            data.all_day = v.get("isAllDay").and_then(Value::as_bool).unwrap_or(false);
            data.title = text("/subject");
            data.description = text("/bodyPreview");
            data.location = text("/location/displayName");
            data.free = text("/showAs") == "free";
            etag = text("/@odata.etag");
            series = v.get("seriesMasterId").and_then(Value::as_str).map(str::to_owned);
            url = text("/webLink");
        }
    }
    Some(RemoteEvent { id, etag, series, url, data })
}

/// Tracks listing pages without publishing a partial result.
struct Pages {
    provider: Provider,
    first: Url,
    seen: BTreeSet<String>,
}

impl Pages {
    fn new(provider: Provider, first: Url) -> Self {
        Self { provider, first, seen: BTreeSet::new() }
    }

    fn visit(&mut self, url: &Url) -> Result<(), Error> {
        if !self.seen.insert(url.to_string()) {
            return Err(Error::Refused("Calendar pagination repeated a page".into()));
        }
        Ok(())
    }

    fn next(&self, page: &Value) -> Result<Option<Url>, Error> {
        let key = if self.provider == Provider::Google { "nextPageToken" } else { "@odata.nextLink" };
        let Some(value) = page.get(key) else { return Ok(None) };
        let invalid = || Error::Refused("Invalid calendar pagination link".into());
        let text = value.as_str().filter(|s| !s.is_empty()).ok_or_else(invalid)?;
        let next = match self.provider {
            Provider::Google => {
                let mut next = self.first.clone();
                next.query_pairs_mut().append_pair("pageToken", text);
                next
            }
            Provider::Microsoft => Url::parse(text).map_err(|_| invalid())?,
        };
        if next.origin() != self.first.origin() {
            return Err(invalid());
        }
        Ok(Some(next))
    }
}

/// A signed-in account. `tokens` are kept up to date and saved in the store.
pub(crate) struct Session {
    pub provider: Provider,
    pub endpoints: Endpoints,
    pub client: OAuthClient,
    pub tokens: Tokens,
    pub secrets: Secrets,
    pub http: Client,
}

impl Session {
    pub fn open(provider: Provider, endpoints: Endpoints, client_id: String, secrets: Secrets) -> Result<Self, Error> {
        let stored = secrets.get(&provider.tokens_entry()).map_err(Error::Offline)?;
        let tokens = stored
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or_else(|| Error::SignIn(format!("Sign in to {} first", provider.name())))?;
        let secret = secrets.get(&provider.secret_entry()).map_err(Error::Offline)?.unwrap_or_default();
        let client = OAuthClient { id: client_id, secret };
        Ok(Self { provider, endpoints, client, tokens, secrets, http: http_client()? })
    }

    async fn renew(&mut self) -> Result<(), Error> {
        let form = self.client.form(&[("grant_type", "refresh_token"), ("refresh_token", &self.tokens.refresh)]);
        match token_request(&self.endpoints.token, &form, &self.tokens.refresh).await {
            Ok(tokens) => {
                self.tokens = tokens;
                save_tokens(&self.secrets, self.provider, &self.tokens).map_err(Error::Offline)
            }
            Err(e) => {
                if matches!(e, Error::SignIn(_)) {
                    // A revoked token is of no use any more.
                    self.secrets.set(&self.provider.tokens_entry(), "").map_err(Error::Offline)?;
                }
                Err(e)
            }
        }
    }

    /// Sends one request with the access token, renewing it when it ran out or is refused.
    async fn send(
        &mut self,
        method: Method,
        url: Url,
        body: Option<&Value>,
        etag: Option<&str>,
    ) -> Result<Value, Error> {
        if self.tokens.expires - Utc::now() < TimeDelta::seconds(60) {
            self.renew().await?;
        }
        let mut renewed = false;
        loop {
            let mut request: RequestBuilder =
                self.http.request(method.clone(), url.clone()).bearer_auth(&self.tokens.access);
            if self.provider == Provider::Microsoft {
                request = request.header("Prefer", "outlook.timezone=\"UTC\"");
            }
            if let Some(etag) = etag.filter(|e| !e.is_empty()) {
                request = request.header(header::IF_MATCH, etag);
            }
            if let Some(body) = body {
                request = request.header(header::CONTENT_TYPE, "application/json").body(body.to_string());
            } else if method == Method::POST {
                request = request.header(header::CONTENT_LENGTH, "0");
            }
            let name = self.provider.name();
            let response = request.send().await.map_err(|_| Error::Offline(format!("Cannot reach {name}")))?;
            let status = response.status();
            if status.as_u16() == 401 && !renewed {
                renewed = true;
                self.renew().await?;
                continue;
            }
            return match status.as_u16() {
                200..300 => {
                    let text = response.text().await.map_err(|_| Error::Offline(format!("Cannot read {name}")))?;
                    Ok(serde_json::from_str(&text).unwrap_or_default())
                }
                401 => Err(Error::SignIn(format!("Sign in to {name} again"))),
                404 | 410 => Err(Error::Gone),
                412 => Err(Error::Conflict),
                408 | 429 | 500.. => Err(Error::Offline(format!("{name} HTTP {status}"))),
                _ => Err(Error::Refused(format!("{name} HTTP {status}"))),
            };
        }
    }

    fn url(&self, parts: &[&str]) -> Result<Url, Error> {
        let invalid = || Error::Refused("Invalid calendar address".into());
        let mut url = Url::parse(&self.endpoints.api).map_err(|_| invalid())?;
        url.path_segments_mut().map_err(|()| invalid())?.pop_if_empty().extend(parts);
        Ok(url)
    }

    /// Every page of a listing.
    async fn all(&mut self, url: Url) -> Result<Vec<Value>, Error> {
        let mut out = vec![];
        let mut next = Some(url.clone());
        let mut pages = Pages::new(self.provider, url);
        while let Some(at) = next {
            pages.visit(&at)?;
            let page = self.send(Method::GET, at, None, None).await?;
            let key = if self.provider == Provider::Google { "items" } else { "value" };
            out.extend(page.get(key).and_then(Value::as_array).into_iter().flatten().cloned());
            next = pages.next(&page)?;
        }
        Ok(out)
    }

    /// The address or name of the account.
    pub async fn account(&mut self) -> Result<String, Error> {
        match self.provider {
            // The id of the primary calendar is the address of the account.
            Provider::Google => {
                let url = self.url(&["calendars", "primary"])?;
                let v = self.send(Method::GET, url, None, None).await?;
                Ok(v.get("id").and_then(Value::as_str).unwrap_or_default().into())
            }
            Provider::Microsoft => {
                let url = self.url(&["me"])?;
                let v = self.send(Method::GET, url, None, None).await?;
                let name = v.get("mail").and_then(Value::as_str).or_else(|| v.get("userPrincipalName")?.as_str());
                Ok(name.unwrap_or_default().into())
            }
        }
    }

    pub async fn calendars(&mut self) -> Result<Vec<Calendar>, Error> {
        let google = self.provider == Provider::Google;
        let url = self.url(if google { &["users", "me", "calendarList"] } else { &["me", "calendars"] })?;
        let items = self.all(url).await?;
        Ok(items
            .iter()
            .filter_map(|v| {
                let text = |k: &str| v.get(k).and_then(Value::as_str);
                Some(Calendar {
                    id: text("id")?.into(),
                    name: text("summaryOverride").or_else(|| text("summary")).or_else(|| text("name"))?.into(),
                    primary: v.get(if google { "primary" } else { "isDefaultCalendar" }).and_then(Value::as_bool)
                        == Some(true),
                    writable: if google {
                        matches!(text("accessRole"), Some("owner" | "writer"))
                    } else {
                        v.get("canEdit").and_then(Value::as_bool) == Some(true)
                    },
                    chosen: false,
                })
            })
            .collect())
    }

    pub async fn events(
        &mut self,
        calendar: &str,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Result<Vec<RemoteEvent>, Error> {
        let provider = self.provider;
        let url = match provider {
            Provider::Google => {
                let mut url = self.url(&["calendars", calendar, "events"])?;
                url.query_pairs_mut()
                    .append_pair("singleEvents", "true")
                    .append_pair("timeMin", &stamp(from))
                    .append_pair("timeMax", &stamp(to))
                    .append_pair("maxResults", "2500");
                url
            }
            Provider::Microsoft => {
                let mut url = self.url(&["me", "calendars", calendar, "calendarView"])?;
                url.query_pairs_mut().append_pair("startDateTime", &stamp(from)).append_pair("endDateTime", &stamp(to));
                url
            }
        };
        Ok(self.all(url).await?.iter().filter_map(|v| event_of(provider, v)).collect())
    }

    fn event_url(&self, calendar: &str, id: Option<&str>) -> Result<Url, Error> {
        let mut parts = match self.provider {
            Provider::Google => vec!["calendars", calendar, "events"],
            Provider::Microsoft if id.is_none() => vec!["me", "calendars", calendar, "events"],
            Provider::Microsoft => vec!["me", "events"],
        };
        parts.extend(id);
        self.url(&parts)
    }

    pub async fn create(&mut self, calendar: &str, data: &EventData) -> Result<(String, String), Error> {
        let url = self.event_url(calendar, None)?;
        let answer = self.send(Method::POST, url, Some(&event_body(self.provider, data)), None).await?;
        let event = event_of(self.provider, &answer);
        event.map(|e| (e.id, e.etag)).ok_or_else(|| Error::Refused("The service named no new event".into()))
    }

    /// The new ETag.
    pub async fn update(&mut self, calendar: &str, id: &str, etag: &str, data: &EventData) -> Result<String, Error> {
        let url = self.event_url(calendar, Some(id))?;
        let body = event_body(self.provider, data);
        let answer = self.send(Method::PATCH, url, Some(&body), Some(etag)).await?;
        Ok(event_of(self.provider, &answer).map(|e| e.etag).unwrap_or_default())
    }

    pub async fn delete(&mut self, calendar: &str, id: &str, etag: &str) -> Result<(), Error> {
        let url = self.event_url(calendar, Some(id))?;
        self.send(Method::DELETE, url, None, Some(etag)).await.map(drop)
    }

    pub async fn revoke(&self) -> bool {
        let Some(url) = &self.endpoints.revoke else { return false };
        let token = if self.tokens.refresh.is_empty() { &self.tokens.access } else { &self.tokens.refresh };
        self.http.post(url).form(&[("token", token)]).send().await.is_ok_and(|r| r.status().is_success())
    }
}

pub(crate) fn save_tokens(secrets: &Secrets, provider: Provider, tokens: &Tokens) -> Result<(), String> {
    let text = serde_json::to_string(tokens).map_err(|_| "Cannot keep the sign-in")?;
    secrets.set(&provider.tokens_entry(), &text)
}

/// The tie of a task or a time block to its event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Link {
    pub provider: Provider,
    pub calendar: String,
    /// Empty while the event is still to be made.
    pub id: String,
    pub etag: String,
    /// What was last put into the queue for it.
    pub data: EventData,
    /// The note the task or block stands in.
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Op {
    Create(EventData),
    Update(EventData),
    Delete,
}

/// One change that has to reach a provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Queued {
    pub provider: Provider,
    pub calendar: String,
    /// The key of the link this change belongs to (`task:<path>`, `block:<id>`); empty for an event of the calendar view.
    pub link: String,
    /// For events of the calendar view; a linked change takes id and ETag of its link when it is sent.
    pub id: String,
    pub etag: String,
    pub op: Op,
}

/// What the app keeps between two starts; no secret is in it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Stored {
    pub accounts: BTreeMap<Provider, Account>,
    pub links: BTreeMap<String, Link>,
    pub queue: Vec<Queued>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Account {
    pub name: String,
    pub connected: Option<DateTime<Utc>>,
    pub refreshed: Option<DateTime<Utc>>,
    pub calendars: Vec<Calendar>,
}

/// A task or block as an event should show it.
#[derive(Clone, Debug)]
pub(crate) struct Wanted {
    pub provider: Provider,
    pub calendar: String,
    pub data: EventData,
    pub source: String,
}

impl Stored {
    fn enqueue(&mut self, key: &str, provider: Provider, calendar: &str, op: Op) {
        // A change that still waits is replaced by the newer one.
        let waiting = self.queue.iter().position(|q| q.link == key && q.calendar == calendar && q.op != Op::Delete);
        match (waiting, &op) {
            (Some(i), Op::Update(data)) => {
                if let Some(q) = self.queue.get_mut(i) {
                    q.op = match q.op {
                        Op::Create(_) => Op::Create(data.clone()),
                        _ => op,
                    };
                    return;
                }
            }
            (Some(i), Op::Delete) => {
                let never_sent = matches!(self.queue.get(i), Some(Queued { op: Op::Create(_), .. }));
                self.queue.remove(i);
                if never_sent {
                    return;
                }
            }
            _ => {}
        }
        let (id, etag) = self.links.get(key).map(|l| (l.id.clone(), l.etag.clone())).unwrap_or_default();
        let link = key.to_owned();
        self.queue.push(Queued { provider, calendar: calendar.into(), link, id, etag, op });
    }

    /// Puts into the queue what makes the linked events of `prefix` match `wanted`. A link whose task or block is not
    /// wanted any more is deleted only when `gone` says that its absence is a fact (the note was read).
    pub fn reconcile(&mut self, prefix: &str, wanted: &BTreeMap<String, Wanted>, gone: impl Fn(&Link) -> bool) {
        let dropped: Vec<(String, Link)> = self
            .links
            .iter()
            .filter(|(k, _)| k.starts_with(prefix) && !wanted.contains_key(*k))
            .filter(|(_, l)| gone(l))
            .map(|(k, l)| (k.clone(), l.clone()))
            .collect();
        for (key, link) in dropped {
            self.enqueue(&key, link.provider, &link.calendar, Op::Delete);
            self.links.remove(&key);
        }
        for (key, want) in wanted {
            let old = self.links.get(key).cloned();
            let link = Link {
                provider: want.provider,
                calendar: want.calendar.clone(),
                data: want.data.clone(),
                source: want.source.clone(),
                ..old.clone().unwrap_or_default()
            };
            match old {
                Some(old) if old.provider == want.provider && old.calendar == want.calendar => {
                    if old.data != want.data {
                        self.links.insert(key.clone(), link);
                        self.enqueue(key, want.provider, &want.calendar, Op::Update(want.data.clone()));
                    } else if old.source != want.source {
                        self.links.insert(key.clone(), link);
                    }
                }
                old => {
                    // Another target: the event leaves the one calendar and is made in the other.
                    if let Some(old) = old {
                        self.enqueue(key, old.provider, &old.calendar, Op::Delete);
                    }
                    self.links.insert(key.clone(), Link { id: String::new(), etag: String::new(), ..link });
                    self.enqueue(key, want.provider, &want.calendar, Op::Create(want.data.clone()));
                }
            }
        }
    }

    /// Sends the queue of one account in its order. What cannot be reached stays; an event changed on both sides stays
    /// as the server has it, and the local version is made beside it as "(conflict)", as the CalDAV sync does.
    pub async fn flush(&mut self, session: &mut Session) -> Vec<String> {
        let mut problems = vec![];
        let mut i = 0;
        while let Some(queued) = self.queue.get(i).cloned() {
            if queued.provider != session.provider {
                i += 1;
                continue;
            }
            // A delete of a link that was dropped carries its own id.
            let link = self.links.get(&queued.link).filter(|l| l.calendar == queued.calendar && !l.id.is_empty());
            let (id, etag) = match (link, &queued.op) {
                (Some(l), Op::Update(_)) => (l.id.clone(), l.etag.clone()),
                _ => (queued.id.clone(), queued.etag.clone()),
            };
            let result = match &queued.op {
                Op::Create(data) => session.create(&queued.calendar, data).await.map(Some),
                Op::Update(data) => {
                    session.update(&queued.calendar, &id, &etag, data).await.map(|new| Some((id.clone(), new)))
                }
                Op::Delete => session.delete(&queued.calendar, &id, &etag).await.map(|()| None),
            };
            match result {
                Ok(made) => {
                    if let Some((id, etag)) = made
                        && let Some(link) = self.links.get_mut(&queued.link).filter(|l| l.calendar == queued.calendar)
                    {
                        (link.id, link.etag) = (id, etag);
                    }
                    self.queue.remove(i);
                }
                Err(e @ (Error::Offline(_) | Error::SignIn(_))) => {
                    problems.push(e.text());
                    break;
                }
                Err(Error::Gone) => match queued.op {
                    // Deleted there while it was changed here: it is made again.
                    Op::Update(data) => {
                        if let Some(q) = self.queue.get_mut(i) {
                            q.op = Op::Create(data);
                        }
                    }
                    _ => {
                        self.queue.remove(i);
                    }
                },
                Err(Error::Conflict) => match queued.op {
                    Op::Update(mut data) => {
                        data.title.push_str(" (conflict)");
                        if let Some(q) = self.queue.get_mut(i) {
                            q.op = Op::Create(data);
                            q.link = String::new();
                        }
                        // The link follows the server's version from now on.
                        if let Some(link) = self.links.get_mut(&queued.link) {
                            link.etag = String::new();
                        }
                        problems.push("An event changed on both sides; yours was added as a copy".into());
                    }
                    _ => {
                        problems.push("An event changed on the server and was not deleted".into());
                        self.queue.remove(i);
                    }
                },
                Err(e) => {
                    problems.push(e.text());
                    self.queue.remove(i);
                }
            }
        }
        problems
    }
}

#[cfg(test)]
#[path = "task_calendars_tests.rs"]
mod tests;
