//! The ad blocking of the web viewer: which request a rule stops, and which elements a page hides.
//! Contract: `docs/contracts.md`, "Web viewer: reader view, saving, ad blocking, history".
//!
//! One [`Blocker`] serves the app. The page asks it through the script of [`SCRIPT`], the proxy of
//! [`crate::proxy`] asks it for the host of each connection.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use gpui::{App, Global};
use serde_json::{Value, json};
use url::Url;

/// The script every page starts with.
pub(crate) const SCRIPT: &str = include_str!("adblock.js");

#[derive(Default)]
struct Rules {
    engine: Option<Engine>,
    enabled: bool,
    /// Hosts whose pages keep their ads.
    allowed: Vec<String>,
}

#[derive(Default)]
pub struct Blocker {
    rules: RwLock<Rules>,
    /// The address each open view shows: what the proxy, which sees no page, takes as the pages that ask.
    pages: Mutex<HashMap<u64, String>>,
    /// The port of the proxy, when one runs.
    proxy: Mutex<Option<u16>>,
}

struct Shared(Arc<Blocker>);

impl Global for Shared {}

/// Hands every view made from now on to `blocker`.
pub fn install(blocker: Arc<Blocker>, cx: &mut App) {
    cx.set_global(Shared(blocker));
}

/// The blocker of the app, when one was installed.
pub fn blocker(cx: &App) -> Option<Arc<Blocker>> {
    cx.try_global::<Shared>().map(|shared| shared.0.clone())
}

fn host_of(address: &str) -> Option<String> {
    Url::parse(address).ok()?.host_str().map(|host| host.trim_end_matches('.').to_ascii_lowercase())
}

/// Whether `host` is `domain` or a host below it.
fn within(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|front| front.is_empty() || front.ends_with('.'))
}

impl Rules {
    fn works_on(&self, page: &str) -> bool {
        self.enabled && !host_of(page).is_some_and(|host| self.allowed.iter().any(|allowed| within(&host, allowed)))
    }

    fn blocks(&self, address: &str, page: &str, kind: &str) -> bool {
        let Some(engine) = self.engine.as_ref().filter(|_| self.works_on(page)) else { return false };
        Request::new(address, page, kind, "get")
            .is_ok_and(|request| engine.check_network_request(&request).should_block())
    }
}

impl Blocker {
    fn read<T>(&self, read: impl FnOnce(&Rules) -> T) -> T {
        read(&self.rules.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn write(&self, write: impl FnOnce(&mut Rules)) {
        write(&mut self.rules.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// Compiles the texts of the lists and the user's own rules, away from any lock, then takes them in.
    pub fn set_rules(&self, lists: Vec<String>, own: &[String]) {
        let mut set = FilterSet::new(false);
        for list in lists {
            set.add_filter_list(list, ParseOptions::default());
        }
        set.add_filter_list(own.join("\n"), ParseOptions::default());
        let engine = Engine::new_with_filter_set(set);
        self.write(|rules| rules.engine = Some(engine));
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.write(|rules| rules.enabled = enabled);
    }

    pub fn set_allowed(&self, hosts: &[String]) {
        let hosts = hosts.iter().map(|host| host.trim().to_ascii_lowercase()).filter(|host| !host.is_empty()).collect();
        self.write(|rules| rules.allowed = hosts);
    }

    pub fn enabled(&self) -> bool {
        self.read(|rules| rules.enabled)
    }

    /// Whether the page at `page` may not load `address`; `kind` is a resource type of the lists.
    pub fn blocks(&self, address: &str, page: &str, kind: &str) -> bool {
        self.read(|rules| rules.blocks(address, page, kind))
    }

    /// Whether no open page may reach `host` at all. The proxy sees no page and no path, so it refuses only what every
    /// open page is refused; a host an open page is on passes.
    pub fn blocks_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let pages: Vec<String> = self.pages.lock().unwrap_or_else(PoisonError::into_inner).values().cloned().collect();
        if pages.is_empty() || pages.iter().any(|page| host_of(page).as_deref() == Some(host.as_str())) {
            return false;
        }
        let address = format!("https://{host}/");
        self.read(|rules| pages.iter().all(|page| rules.blocks(&address, page, "other")))
    }

    /// The selectors the page at `page` hides by the rules of its host.
    pub fn hidden(&self, page: &str) -> Vec<String> {
        self.read(|rules| {
            let Some(engine) = rules.engine.as_ref().filter(|_| rules.works_on(page)) else { return Vec::new() };
            engine.url_cosmetic_resources(page).hide_selectors.into_iter().collect()
        })
    }

    /// The selectors of the general rules for the classes and ids the page has.
    pub fn hidden_by_names(&self, page: &str, classes: &[String], ids: &[String]) -> Vec<String> {
        self.read(|rules| {
            let Some(engine) = rules.engine.as_ref().filter(|_| rules.works_on(page)) else { return Vec::new() };
            let resources = engine.url_cosmetic_resources(page);
            if resources.generichide {
                return Vec::new();
            }
            engine.hidden_class_id_selectors(classes, ids, &resources.exceptions)
        })
    }

    pub(crate) fn show_page(&self, view: u64, address: &str) {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner).insert(view, address.to_owned());
    }

    pub(crate) fn close_page(&self, view: u64) {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner).remove(&view);
    }

    /// Starts the proxy of the app, once, and gives its port.
    pub fn start_proxy(self: &Arc<Self>, upstream: crate::proxy::Upstreams) -> Option<u16> {
        let mut port = self.proxy.lock().unwrap_or_else(PoisonError::into_inner);
        if port.is_none() {
            let started = crate::proxy::Proxy::start(self.clone(), upstream).ok()?;
            *port = Some(started.port());
            // It serves as long as the app runs.
            std::mem::forget(started);
        }
        *port
    }

    pub fn proxy_port(&self) -> Option<u16> {
        *self.proxy.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the script of a page sent: the answer to run in the page, and the address it was refused, if any.
pub(crate) fn answer(blocker: &Blocker, page: &str, message: &str) -> (Option<String>, Option<String>) {
    let Ok(message) = serde_json::from_str::<Value>(message) else { return (None, None) };
    let text = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default();
    let names = |key: &str| -> Vec<String> {
        let list = message.get(key).and_then(Value::as_array);
        list.into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
    };
    let hide = |selectors: Vec<String>| {
        (!selectors.is_empty()).then(|| format!("window.__olivineBlock?.hide({})", json!(selectors)))
    };
    match text("k") {
        "ask" => {
            let Some(id) = message.get("id").and_then(Value::as_u64) else { return (None, None) };
            let address = text("url");
            let refused = blocker.blocks(address, page, text("type"));
            let script = format!("window.__olivineBlock?.answer({id},{refused})");
            (Some(script), refused.then(|| address.to_owned()))
        }
        // An element did not load: counted when a rule is why.
        "failed" => {
            let address = text("url");
            (None, blocker.blocks(address, page, text("type")).then(|| address.to_owned()))
        }
        "start" => (hide(blocker.hidden(page)), None),
        "names" => (hide(blocker.hidden_by_names(page, &names("classes"), &names("ids"))), None),
        _ => (None, None),
    }
}

/// How long the text of a list says it stays good: its line `! Expires: 4 days`.
pub fn expires(list: &str) -> Option<Duration> {
    let value = list.lines().take(50).find_map(|line| line.strip_prefix('!')?.trim().strip_prefix("Expires:"))?;
    let mut words = value.split_whitespace();
    let amount: u64 = words.next()?.parse().ok()?;
    let unit = if words.next()?.starts_with("hour") { 60 * 60 } else { 24 * 60 * 60 };
    Some(Duration::from_secs(amount.max(1).saturating_mul(unit)))
}

/// The set of the addresses a page was refused.
pub(crate) type Stopped = HashSet<String>;

#[cfg(test)]
#[path = "adblock_tests.rs"]
mod tests;
