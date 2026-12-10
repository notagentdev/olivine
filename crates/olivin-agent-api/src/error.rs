use std::fmt;

pub const API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    ParseError,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    Internal,
    Unauthorized,
    PermissionDenied,
    NotFound,
    Exists,
    Conflict,
    Failed,
}

impl ErrorCode {
    pub fn name(self) -> &'static str {
        match self {
            Self::ParseError => "parse_error",
            Self::InvalidRequest => "invalid_request",
            Self::MethodNotFound => "method_not_found",
            Self::InvalidParams => "invalid_params",
            Self::Internal => "internal",
            Self::Unauthorized => "unauthorized",
            Self::PermissionDenied => "permission_denied",
            Self::NotFound => "not_found",
            Self::Exists => "exists",
            Self::Conflict => "conflict",
            Self::Failed => "failed",
        }
    }

    pub fn number(self) -> i64 {
        match self {
            Self::ParseError => -32700,
            Self::InvalidRequest => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
            Self::Internal => -32603,
            Self::Unauthorized => -32001,
            Self::PermissionDenied => -32002,
            Self::NotFound => -32003,
            Self::Exists => -32004,
            Self::Conflict => -32005,
            Self::Failed => -32006,
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name {
            "parse_error" => Some(Self::ParseError),
            "invalid_request" => Some(Self::InvalidRequest),
            "method_not_found" => Some(Self::MethodNotFound),
            "invalid_params" => Some(Self::InvalidParams),
            "internal" => Some(Self::Internal),
            "unauthorized" => Some(Self::Unauthorized),
            "permission_denied" => Some(Self::PermissionDenied),
            "not_found" => Some(Self::NotFound),
            "exists" => Some(Self::Exists),
            "conflict" => Some(Self::Conflict),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    pub(crate) fn from_number(number: i64) -> Option<Self> {
        match number {
            -32700 => Some(Self::ParseError),
            -32600 => Some(Self::InvalidRequest),
            -32601 => Some(Self::MethodNotFound),
            -32602 => Some(Self::InvalidParams),
            -32603 => Some(Self::Internal),
            -32001 => Some(Self::Unauthorized),
            -32002 => Some(Self::PermissionDenied),
            -32003 => Some(Self::NotFound),
            -32004 => Some(Self::Exists),
            -32005 => Some(Self::Conflict),
            -32006 => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    pub needs: Option<String>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), needs: None }
    }

    pub(crate) fn permission_denied(message: impl Into<String>, needs: String) -> Self {
        Self { code: ErrorCode::PermissionDenied, message: message.into(), needs: Some(needs) }
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.name(), self.message)
    }
}

impl std::error::Error for ApiError {}
