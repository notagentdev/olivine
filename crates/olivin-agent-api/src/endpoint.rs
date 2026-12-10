use std::fs;
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::fs_util::atomic_write;

const PROBE_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub pid: u32,
    pub port: u16,
    pub vault: PathBuf,
    pub api: u32,
}

/// `<config dir>/olivin/run`.
pub fn default_run_dir() -> PathBuf {
    dirs::config_dir().map_or_else(|| PathBuf::from("run"), |dir| dir.join("olivin").join("run"))
}

/// Every endpoint file of `run_dir` whose port takes a connection.
/// A file whose port refuses is deleted: its app is gone.
pub fn endpoints(run_dir: &Path) -> Vec<Endpoint> {
    let Ok(entries) = fs::read_dir(run_dir) else {
        return Vec::new();
    };
    let mut live = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
        if is_hidden || path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(endpoint) = serde_json::from_slice::<Endpoint>(&bytes) else {
            continue;
        };
        let addr = SocketAddr::from(([127, 0, 0, 1], endpoint.port));
        if TcpStream::connect_timeout(&addr, PROBE_TIMEOUT).is_ok() {
            live.push(endpoint);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
    live.sort_by_key(|ep| (ep.pid, ep.port));
    live
}

pub(crate) fn write_endpoint(file: &Path, endpoint: &Endpoint) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(endpoint).map_err(io::Error::other)?;
    atomic_write(file, &json, false)
}
