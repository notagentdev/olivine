//! The agent API core: wire protocol, method list, access rules, profiles file, endpoint files, server and client.

mod access;
mod client;
mod endpoint;
mod error;
mod fs_util;
mod methods;
mod profiles;
mod server;
mod wire;

#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod methods_tests;
#[cfg(test)]
mod profiles_tests;
#[cfg(test)]
mod server_tests;

pub use access::{Decision, Otherwise, Profile, check_rule, refusal, rule_for};
pub use client::{Client, ClientError};
pub use endpoint::{Endpoint, default_run_dir, endpoints};
pub use error::{API_VERSION, ApiError, ErrorCode};
pub use methods::{Access, EVENT_KINDS, Method, Param, ParamKind, Resource, method, methods};
pub use profiles::{Agents, new_token};
pub use server::{Answer, Answered, Ask, Call, Event, Incoming, Server, local_call};
