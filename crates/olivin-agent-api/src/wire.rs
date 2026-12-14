use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value, json};

use crate::error::{ApiError, ErrorCode};

pub(crate) const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

pub(crate) enum LineOutcome {
    Line(Vec<u8>),
    Eof,
    TooLong,
    Stopped,
}

/// Reads one `\n`-terminated line up to `max_bytes`, preserving partial bytes across
/// read timeouts so callers can check `stopped` without corrupting slow frames.
pub(crate) fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    stopped: &AtomicBool,
) -> io::Result<LineOutcome> {
    let mut buf = Vec::new();
    loop {
        if stopped.load(Ordering::Acquire) {
            return Ok(LineOutcome::Stopped);
        }
        match reader.fill_buf() {
            Ok(&[]) => return Ok(LineOutcome::Eof),
            Ok(chunk) => {
                if let Some(pos) = chunk.iter().position(|&b| b == b'\n') {
                    if buf.len().saturating_add(pos) > max_bytes {
                        reader.consume(pos + 1);
                        return Ok(LineOutcome::TooLong);
                    }
                    if let Some(slice) = chunk.get(..pos) {
                        buf.extend_from_slice(slice);
                    }
                    reader.consume(pos + 1);
                    if buf.last() == Some(&b'\r') {
                        buf.pop();
                    }
                    return Ok(LineOutcome::Line(buf));
                }
                let len = chunk.len();
                if buf.len().saturating_add(len) > max_bytes {
                    reader.consume(len);
                    return Ok(LineOutcome::TooLong);
                }
                buf.extend_from_slice(chunk);
                reader.consume(len);
            }
            Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                continue;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
}

pub(crate) enum ParsedRequest {
    Request { id: Value, method: String, params: Map<String, Value> },
    Notification,
    Error { id: Value, error: ApiError },
}

pub(crate) fn parse_request(line: &[u8]) -> ParsedRequest {
    let Ok(text) = std::str::from_utf8(line) else {
        return ParsedRequest::Error {
            id: Value::Null,
            error: ApiError::new(ErrorCode::ParseError, "line is not valid UTF-8"),
        };
    };
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return ParsedRequest::Error {
            id: Value::Null,
            error: ApiError::new(ErrorCode::ParseError, "line is not valid JSON"),
        };
    };
    let Value::Object(mut obj) = value else {
        return ParsedRequest::Error {
            id: Value::Null,
            error: ApiError::new(ErrorCode::InvalidRequest, "request must be a JSON object"),
        };
    };

    let raw_id = obj.remove("id");
    let valid_id = match &raw_id {
        Some(v) if matches!(v, Value::String(_) | Value::Number(_) | Value::Null) => Some(v.clone()),
        _ => None,
    };
    let echo_id = valid_id.clone().unwrap_or(Value::Null);

    let jsonrpc_ok = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let method = obj.remove("method").and_then(|v| match v {
        Value::String(s) => Some(s),
        _ => None,
    });

    if !jsonrpc_ok {
        return ParsedRequest::Error {
            id: echo_id,
            error: ApiError::new(ErrorCode::InvalidRequest, "missing or invalid jsonrpc version"),
        };
    }
    let Some(method) = method else {
        return ParsedRequest::Error {
            id: echo_id,
            error: ApiError::new(ErrorCode::InvalidRequest, "method must be a string"),
        };
    };

    let Some(id_val) = raw_id else {
        return ParsedRequest::Notification;
    };
    if !matches!(id_val, Value::String(_) | Value::Number(_) | Value::Null) {
        return ParsedRequest::Error {
            id: Value::Null,
            error: ApiError::new(ErrorCode::InvalidRequest, "id must be a string, number, or null"),
        };
    }

    let params = match obj.remove("params") {
        None => Map::new(),
        Some(Value::Object(map)) => map,
        Some(_) => {
            return ParsedRequest::Error {
                id: id_val,
                error: ApiError::new(ErrorCode::InvalidRequest, "params must be a JSON object"),
            };
        }
    };

    ParsedRequest::Request { id: id_val, method, params }
}

pub(crate) fn encode_result(id: &Value, result: &Value) -> io::Result<Vec<u8>> {
    let msg = json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    });
    encode_line(&msg)
}

pub(crate) fn encode_error(id: &Value, error: &ApiError) -> io::Result<Vec<u8>> {
    let mut data = Map::new();
    data.insert("code".to_string(), Value::String(error.code.name().to_string()));
    if let Some(needs) = &error.needs {
        data.insert("needs".to_string(), Value::String(needs.clone()));
    }
    let msg = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": error.code.number(),
            "message": error.message,
            "data": Value::Object(data),
        },
    });
    encode_line(&msg)
}

pub(crate) fn encode_line(value: &Value) -> io::Result<Vec<u8>> {
    let mut out = serde_json::to_vec(value).map_err(io::Error::other)?;
    out.push(b'\n');
    Ok(out)
}

pub(crate) fn write_frame<W: Write>(writer: &mut W, frame: &[u8]) -> io::Result<()> {
    writer.write_all(frame)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn stopped_reader_consumes_nothing_and_unterminated_input_is_bounded() {
        let stopped = AtomicBool::new(true);
        let mut bytes = &b"abcde"[..];
        assert!(matches!(read_bounded_line(&mut bytes, 4, &stopped).unwrap(), LineOutcome::Stopped));
        assert_eq!(bytes, b"abcde");
        stopped.store(false, Ordering::Release);
        assert!(matches!(read_bounded_line(&mut bytes, 4, &stopped).unwrap(), LineOutcome::TooLong));
    }

    #[test]
    fn fragmented_frames_count_bytes_and_never_deliver_unterminated_json() {
        let stopped = AtomicBool::new(false);
        let mut reader = BufReader::with_capacity(2, "书\r\n{}".as_bytes());
        assert!(
            matches!(read_bounded_line(&mut reader, 4, &stopped).unwrap(), LineOutcome::Line(line) if line == "书".as_bytes())
        );
        assert!(matches!(read_bounded_line(&mut reader, 4, &stopped).unwrap(), LineOutcome::Eof));
        let mut oversized = BufReader::with_capacity(2, "😀!\n".as_bytes());
        assert!(matches!(read_bounded_line(&mut oversized, 4, &stopped).unwrap(), LineOutcome::TooLong));
    }

    #[test]
    fn request_errors_echo_only_valid_ids() {
        for (id, echo) in [(json!("😀"), json!("😀")), (json!(false), Value::Null), (json!([]), Value::Null)] {
            let request = json!({"jsonrpc":"2.0", "id":id, "method":"note.read", "params":[]});
            let ParsedRequest::Error { id, error } = parse_request(request.to_string().as_bytes()) else {
                panic!("{request}")
            };
            assert_eq!(error.code, ErrorCode::InvalidRequest);
            assert_eq!(id, echo);
        }
    }

    #[test]
    fn explicit_null_id_receives_an_answer_unlike_a_notification() {
        assert!(matches!(parse_request(br#"{"jsonrpc":"2.0","method":"auth"}"#), ParsedRequest::Notification));
        assert!(
            matches!(parse_request(br#"{"jsonrpc":"2.0","method":"auth","id":null}"#), ParsedRequest::Request { id: Value::Null, params, .. } if params.is_empty())
        );
    }
}
