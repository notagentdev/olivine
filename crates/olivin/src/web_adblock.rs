//! The lists of the ad blocking: loaded when the switch is first used, refreshed as each says, kept in the data folder
//! of the app. The matching and the proxy are in `olivin-web-view`.
//! Contract: `docs/contracts.md`, "Web viewer: reader view, saving, ad blocking, history".

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui::{App, Global};
use olivin_web_view::adblock::{self, Blocker};
use olivin_web_view::proxy::{Upstream, Upstreams};
use sha2::{Digest, Sha256};

/// EasyList and EasyPrivacy.
#[cfg(test)]
pub(crate) const LISTS: [&str; 0] = [];
/// EasyList and EasyPrivacy.
#[cfg(not(test))]
pub(crate) const LISTS: [&str; 2] =
    ["https://easylist.to/easylist/easylist.txt", "https://easylist.to/easylist/easyprivacy.txt"];
/// The age a list is refreshed at when it says none.
const AGE: Duration = Duration::from_secs(4 * 24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(60);

/// What the settings ask of the blocking.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub enabled: bool,
    /// The lists of the user, beside [`LISTS`].
    pub lists: Vec<String>,
    pub rules: Vec<String>,
    pub allowed: Vec<String>,
    pub folder: Option<PathBuf>,
}

/// One list and what became of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListStatus {
    pub address: String,
    pub said: String,
}

#[derive(Default)]
pub(crate) struct Lists {
    pub statuses: Vec<ListStatus>,
    pub loading: bool,
    /// What the rules in use were made of.
    used: Option<(Vec<String>, Vec<String>)>,
    wanted: Wanted,
    again: bool,
    checked: Option<Instant>,
}

impl Global for Lists {}

/// Why requests are not stopped before they leave, when they are not.
pub(crate) struct NoProxy(pub &'static str);

impl Global for NoProxy {}

/// Installs the blocker every web view of the app asks, and its proxy where the system lets a web view use one.
pub(crate) fn init(cx: &mut App) {
    let blocker: Arc<Blocker> = Arc::default();
    if !cfg!(test) {
        match upstreams() {
            Ok(upstreams) => {
                if blocker.start_proxy(upstreams).is_none() {
                    cx.set_global(NoProxy("The proxy of the app could not start: only the page rules hold."));
                }
            }
            Err(reason) => cx.set_global(NoProxy(reason)),
        }
    }
    adblock::install(blocker, cx);
}

/// The settings line on the reach of the blocking, when the proxy is missing.
pub(crate) fn limit(cx: &App) -> Option<&'static str> {
    cx.try_global::<NoProxy>().map(|limit| limit.0)
}

pub(crate) fn statuses(cx: &App) -> Vec<ListStatus> {
    cx.try_global::<Lists>().map(|lists| lists.statuses.clone()).unwrap_or_default()
}

pub(crate) fn loading(cx: &App) -> bool {
    cx.try_global::<Lists>().is_some_and(|lists| lists.loading)
}

/// Whether it is time to look for expired lists again.
pub(crate) fn due(cx: &App) -> bool {
    let checked = cx.try_global::<Lists>().and_then(|lists| lists.checked);
    checked.is_none_or(|checked| checked.elapsed() >= Duration::from_secs(60 * 60))
}

/// Takes in what the settings ask. The lists are read, and loaded when they are due, away from the window; `force`
/// loads every one of them now.
pub(crate) fn apply(wanted: Wanted, force: bool, cx: &mut App) {
    let Some(blocker) = adblock::blocker(cx) else { return };
    blocker.set_allowed(&wanted.allowed);
    blocker.set_enabled(wanted.enabled);
    let lists = cx.default_global::<Lists>();
    lists.wanted = wanted;
    if !lists.wanted.enabled {
        return;
    }
    if lists.loading {
        lists.again = true;
        return;
    }
    lists.loading = true;
    lists.checked = Some(Instant::now());
    let wanted = lists.wanted.clone();
    let used = lists.used.clone();
    let job = cx.background_executor().spawn(async move { work(&blocker, wanted, used, force) });
    cx.spawn(async move |cx| {
        let (statuses, used) = job.await;
        let _ = cx.update(|cx| {
            let lists = cx.default_global::<Lists>();
            lists.statuses = statuses;
            lists.used = Some(used);
            lists.loading = false;
            if std::mem::take(&mut lists.again) {
                let wanted = lists.wanted.clone();
                apply(wanted, false, cx);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

type Used = (Vec<String>, Vec<String>);

/// Loads what is due and compiles the rules when anything of them changed.
fn work(blocker: &Blocker, wanted: Wanted, used: Option<Used>, force: bool) -> (Vec<ListStatus>, Used) {
    let mut addresses: Vec<String> = LISTS.iter().map(|list| (*list).to_owned()).collect();
    for list in &wanted.lists {
        if !addresses.contains(list) {
            addresses.push(list.clone());
        }
    }
    let mut texts = Vec::new();
    let mut statuses = Vec::new();
    let mut changed = false;
    for address in &addresses {
        let loaded = match &wanted.folder {
            Some(folder) => refresh(folder, address, SystemTime::now(), force),
            None => Loaded { text: None, fresh: false, said: "There is no folder for the lists".to_owned() },
        };
        changed |= loaded.fresh;
        statuses.push(ListStatus { address: address.clone(), said: loaded.said });
        texts.extend(loaded.text);
    }
    let now = (addresses, wanted.rules);
    if changed || used.as_ref() != Some(&now) {
        blocker.set_rules(texts, &now.1);
    }
    (statuses, now)
}

struct Loaded {
    text: Option<String>,
    /// Whether it was loaded just now.
    fresh: bool,
    said: String,
}

pub(crate) fn file_of(folder: &Path, address: &str) -> PathBuf {
    let mut name = String::with_capacity(68);
    for byte in Sha256::digest(address.as_bytes()) {
        let _ = write!(&mut name, "{byte:02x}");
    }
    name.push_str(".txt");
    folder.join(name)
}

/// The list of `address`: from the folder, loaded anew when it is missing or old. A list that cannot be loaded keeps
/// its old state and says so.
fn refresh(folder: &Path, address: &str, now: SystemTime, force: bool) -> Loaded {
    let file = file_of(folder, address);
    let old = fs::read_to_string(&file).ok();
    let age = fs::metadata(&file)
        .and_then(|file| file.modified())
        .ok()
        .map(|written| now.duration_since(written).unwrap_or_default());
    let due = match (&old, age) {
        (Some(text), Some(age)) => age >= adblock::expires(text).unwrap_or(AGE),
        _ => true,
    };
    let rules = |text: &str| format!("{} lines", text.lines().count());
    if !due && !force {
        let said = old.as_deref().map(rules).unwrap_or_default();
        return Loaded { text: old, fresh: false, said };
    }
    let loaded = download(address).and_then(|text| {
        let part = file.with_extension("new");
        fs::create_dir_all(folder)
            .and_then(|()| fs::write(&part, &text))
            .and_then(|()| fs::rename(&part, &file))
            .map_err(|error| format!("cannot keep it: {error}"))?;
        Ok(text)
    });
    match loaded {
        Ok(text) => {
            let said = format!("{}, loaded now", rules(&text));
            Loaded { text: Some(text), fresh: true, said }
        }
        Err(error) => {
            let kept = if old.is_some() { "the old state is kept" } else { "there is no old state" };
            Loaded { text: old, fresh: false, said: format!("Not loaded: {error}; {kept}") }
        }
    }
}

fn download(address: &str) -> Result<String, String> {
    let runtime =
        tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|error| error.to_string())?;
    runtime.block_on(async {
        let client = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .user_agent("Olivine")
            .build()
            .map_err(|error| error.to_string())?;
        let answer = client.get(address).send().await.map_err(|_| "cannot reach the address".to_owned())?;
        if !answer.status().is_success() {
            return Err(format!("the server answered {}", answer.status().as_u16()));
        }
        let text = answer.text().await.map_err(|_| "the download was interrupted".to_owned())?;
        // A sign-in page or an error page is no list.
        if text.trim().is_empty() || text.trim_start().starts_with('<') {
            return Err("the address gave no list".to_owned());
        }
        Ok(text)
    })
}

/// The proxies the user set for the system, so that the proxy of the app goes out through them. An `Err` says why
/// the app's proxy must not be used.
fn upstreams() -> Result<Upstreams, &'static str> {
    if cfg!(target_os = "macos") {
        let version = output("sw_vers", &["-productVersion"]).unwrap_or_default();
        let major = version.split('.').next().and_then(|major| major.trim().parse::<u32>().ok());
        if major.is_none_or(|major| major < 14) {
            return Err("Before macOS 14 only the page rules hold: no request is stopped on its way out.");
        }
        let settings =
            output("scutil", &["--proxy"]).ok_or("The system's proxy cannot be read: only the page rules hold.")?;
        from_scutil(&settings)
    } else if cfg!(target_os = "windows") {
        let settings = output("reg", &["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings"])
            .ok_or("The system's proxy cannot be read: only the page rules hold.")?;
        from_registry(&settings)
    } else {
        Err("This system has no web view, so there is nothing to stop.")
    }
}

fn output(program: &str, arguments: &[&str]) -> Option<String> {
    let output = std::process::Command::new(program).args(arguments).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

const AUTOMATIC: &str =
    "The system finds its proxy by a script, which the app cannot follow: only the page rules hold.";

/// `scutil --proxy` of macOS: `Key : value` lines, the exceptions as `0 : *.local`.
pub(crate) fn from_scutil(text: &str) -> Result<Upstreams, &'static str> {
    let pairs: Vec<(&str, &str)> =
        text.lines().filter_map(|line| line.split_once(" : ")).map(|(key, value)| (key.trim(), value.trim())).collect();
    let value = |wanted: &str| pairs.iter().find(|(key, _)| *key == wanted).map(|(_, value)| *value);
    if value("ProxyAutoConfigEnable") == Some("1") || value("ProxyAutoDiscoveryEnable") == Some("1") {
        return Err(AUTOMATIC);
    }
    let set = |kind: &str| {
        (value(&format!("{kind}Enable")) == Some("1")).then_some(())?;
        let host = value(&format!("{kind}Proxy"))?.to_owned();
        let port = value(&format!("{kind}Port"))?.parse().ok()?;
        Some((host, port))
    };
    let http = |(host, port)| Upstream::Http { host, port };
    let socks = set("SOCKS").map(|(host, port)| Upstream::Socks { host, port });
    Ok(Upstreams {
        http: set("HTTP").map(http).or_else(|| socks.clone()),
        https: set("HTTPS").map(http).or(socks),
        bypass: pairs
            .iter()
            .filter(|(key, _)| key.parse::<u32>().is_ok())
            .map(|(_, host)| (*host).to_owned())
            .collect(),
    })
}

/// `reg query` of the Internet Settings of Windows: `Name  REG_TYPE  value`.
pub(crate) fn from_registry(text: &str) -> Result<Upstreams, &'static str> {
    let value = |wanted: &str| {
        text.lines().find_map(|line| {
            let mut parts = line.split_whitespace();
            (parts.next()? == wanted).then_some(())?;
            parts.next()?;
            parts.next()
        })
    };
    if value("AutoConfigURL").is_some() {
        return Err(AUTOMATIC);
    }
    if value("ProxyEnable") != Some("0x1") {
        return Ok(Upstreams::default());
    }
    let server = value("ProxyServer").unwrap_or_default();
    // `host:port` for all, or `http=host:port;https=host:port;socks=host:port`.
    let of = |kind: &str| {
        let entry = server.split(';').find_map(|entry| match entry.split_once('=') {
            Some((name, address)) => (name == kind).then_some(address),
            None => (kind != "socks").then_some(entry),
        })?;
        let (host, port) = entry.rsplit_once(':')?;
        Some((host.to_owned(), port.parse().ok()?))
    };
    let http = |(host, port)| Upstream::Http { host, port };
    let socks = of("socks").map(|(host, port)| Upstream::Socks { host, port });
    Ok(Upstreams {
        http: of("http").map(http).or_else(|| socks.clone()),
        https: of("https").map(http).or(socks),
        bypass: value("ProxyOverride")
            .unwrap_or_default()
            .split(';')
            .filter(|host| *host != "<local>")
            .map(str::to_owned)
            .collect(),
    })
}

#[cfg(test)]
#[path = "web_adblock_tests.rs"]
mod tests;
