use std::collections::VecDeque;
use std::fmt;
use std::io::{self, BufReader};
use std::net::TcpStream;
use std::sync::atomic::AtomicBool;

use serde_json::{Map, Value, json};

use crate::error::{ApiError, ErrorCode};
use crate::wire::{LineOutcome, MAX_LINE_BYTES, encode_line, read_bounded_line, write_frame};

#[derive(Debug)]
pub enum ClientError {
    Io(io::Error),
    Api(ApiError),
    Protocol(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "io error: {err}"),
            Self::Api(err) => write!(f, "{err}"),
            Self::Protocol(msg) => write!(f, "protocol error: {msg}"),
        }
    }
}

impl std::error::Error for ClientError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Api(err) => Some(err),
            Self::Protocol(_) => None,
        }
    }
}

impl From<io::Error> for ClientError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

pub struct Client {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    profile: String,
    next_id: u64,
    events: VecDeque<Value>,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("profile", &self.profile)
            .field("next_id", &self.next_id)
            .field("queued_events", &self.events.len())
            .finish()
    }
}

impl Client {
    /// Connects to `127.0.0.1:<port>` and sends `auth`.
    pub fn connect(port: u16, token: &str, client: &str) -> Result<Client, ClientError> {
        let stream = TcpStream::connect(("127.0.0.1", port))?;
        let _ = stream.set_nodelay(true);
        let writer = stream.try_clone()?;
        let mut handle = Client {
            reader: BufReader::new(stream),
            writer,
            profile: String::new(),
            next_id: 1,
            events: VecDeque::new(),
        };

        let mut params = Map::new();
        params.insert("token".to_string(), Value::String(token.to_string()));
        params.insert("client".to_string(), Value::String(client.to_string()));
        let result = handle.call("auth", params)?;
        let Some(profile) = result.get("profile").and_then(Value::as_str) else {
            return Err(ClientError::Protocol("auth response missing profile".to_string()));
        };
        if result.get("api").and_then(Value::as_u64).is_none() {
            return Err(ClientError::Protocol("auth response missing api version".to_string()));
        }
        handle.profile = profile.to_string();
        Ok(handle)
    }

    pub fn profile(&self) -> &str {
        &self.profile
    }

    pub fn call(&mut self, method: &str, params: Map<String, Value>) -> Result<Value, ClientError> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": Value::Object(params),
        });
        let frame = encode_line(&request)?;
        write_frame(&mut self.writer, &frame)?;

        loop {
            let mut obj = self.read_object()?;
            if !obj.contains_key("id") && obj.get("method").and_then(Value::as_str) == Some("event") {
                self.events.push_back(obj.remove("params").unwrap_or(Value::Null));
                continue;
            }
            let Some(resp_id) = obj.get("id").and_then(Value::as_u64) else {
                return Err(ClientError::Protocol("response missing numeric id".to_string()));
            };
            if resp_id != id {
                return Err(ClientError::Protocol(format!("unexpected response id {resp_id}, expected {id}")));
            }
            if let Some(error) = obj.remove("error") {
                return Err(parse_api_error(&error));
            }
            if let Some(result) = obj.remove("result") {
                return Ok(result);
            }
            return Err(ClientError::Protocol("response had neither result nor error".to_string()));
        }
    }

    /// Blocks until the next event and gives its `params`. An event that arrives while `call` waits is kept, in order.
    pub fn next_event(&mut self) -> Result<Value, ClientError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }
        let mut obj = self.read_object()?;
        if !obj.contains_key("id") && obj.get("method").and_then(Value::as_str) == Some("event") {
            return Ok(obj.remove("params").unwrap_or(Value::Null));
        }
        Err(ClientError::Protocol("expected event notification".to_string()))
    }

    fn read_object(&mut self) -> Result<Map<String, Value>, ClientError> {
        static NEVER_STOP: AtomicBool = AtomicBool::new(false);
        let bytes = match read_bounded_line(&mut self.reader, MAX_LINE_BYTES, &NEVER_STOP)? {
            LineOutcome::Line(bytes) => bytes,
            LineOutcome::Eof | LineOutcome::Stopped => {
                return Err(ClientError::Io(io::Error::new(io::ErrorKind::UnexpectedEof, "connection closed")));
            }
            LineOutcome::TooLong => {
                return Err(ClientError::Protocol("server line exceeded maximum size".to_string()));
            }
        };
        let text =
            std::str::from_utf8(&bytes).map_err(|_| ClientError::Protocol("server sent non-UTF-8 line".to_string()))?;
        let value: Value = serde_json::from_str(text)
            .map_err(|err| ClientError::Protocol(format!("server sent invalid JSON: {err}")))?;
        match value {
            Value::Object(map) => Ok(map),
            _ => Err(ClientError::Protocol("server message was not a JSON object".to_string())),
        }
    }
}

fn parse_api_error(error: &Value) -> ClientError {
    let Some(obj) = error.as_object() else {
        return ClientError::Protocol("error field was not an object".to_string());
    };
    let data = obj.get("data").and_then(Value::as_object);
    let by_name = data.and_then(|d| d.get("code")).and_then(Value::as_str).and_then(ErrorCode::from_name);
    let by_number = obj.get("code").and_then(Value::as_i64).and_then(ErrorCode::from_number);
    let Some(code) = by_name.or(by_number) else {
        return ClientError::Protocol("unknown error code in response".to_string());
    };
    let message = obj.get("message").and_then(Value::as_str).unwrap_or("").to_string();
    let needs = data.and_then(|d| d.get("needs")).and_then(Value::as_str).map(str::to_string);
    ClientError::Api(ApiError { code, message, needs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::encode_error;

    #[test]
    fn error_frames_round_trip_by_name_and_by_number() {
        for (code, name, number) in [
            (ErrorCode::ParseError, "parse_error", -32700),
            (ErrorCode::InvalidRequest, "invalid_request", -32600),
            (ErrorCode::MethodNotFound, "method_not_found", -32601),
            (ErrorCode::InvalidParams, "invalid_params", -32602),
            (ErrorCode::Internal, "internal", -32603),
            (ErrorCode::Unauthorized, "unauthorized", -32001),
            (ErrorCode::PermissionDenied, "permission_denied", -32002),
            (ErrorCode::NotFound, "not_found", -32003),
            (ErrorCode::Exists, "exists", -32004),
            (ErrorCode::Conflict, "conflict", -32005),
            (ErrorCode::Failed, "failed", -32006),
        ] {
            let expected = ApiError::new(code, "笔记.md\nchanged");
            let bytes = encode_error(&json!("req"), &expected).unwrap();
            let frame: Value = serde_json::from_slice(&bytes).unwrap();
            let error = &frame["error"];
            assert_eq!(error["code"], number);
            assert_eq!(error["data"], json!({"code": name}));
            for field in ["code", "data"] {
                let mut partial = error.clone();
                partial.as_object_mut().unwrap().remove(field);
                assert!(matches!(parse_api_error(&partial), ClientError::Api(err) if err == expected));
            }
        }
    }

    #[test]
    fn permission_errors_preserve_the_suggested_rule() {
        let error = ApiError::permission_denied("denied", "read:书.md".into());
        let bytes = encode_error(&json!(1), &error).unwrap();
        let frame: Value = serde_json::from_slice(&bytes).unwrap();
        assert!(matches!(parse_api_error(&frame["error"]), ClientError::Api(err) if err == error));
    }

    #[test]
    fn malformed_or_unknown_errors_are_protocol_errors() {
        for error in [Value::Null, json!({}), json!({"code": 42, "data": {"code": "unknown"}})] {
            assert!(matches!(parse_api_error(&error), ClientError::Protocol(_)));
        }
    }
}
