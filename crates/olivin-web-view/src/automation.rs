//! The scripts that read a page and act on it, and the refs of a snapshot.
//! Contract: `docs/contracts.md`, "olivin-web-view", `automation`, and "The pages of the web viewer".
//!
//! Ported from NotMux (`browser_automation.rs`, MIT), which ported them from agent-browser of Vercel Labs
//! (Apache-2.0). Changed here: every script checks the address first and gives `url`; a selector leads to exactly
//! its element; the name of a text field never comes from its value; an action checks role and name again; limits
//! of the snapshot; no value of a password field.
//!
//! The snapshot also looks inside open shadow roots and into frames that belong to the granted page: a frame is
//! read only when it is at the exact address of the grant, or when it inherits that page (`about:blank`,
//! `about:srcdoc`). A ref of such an element carries the way to it instead of a plain selector, and an action
//! walks that way again and checks every step before it touches anything.

use std::collections::HashMap;

use serde_json::{Value, json};

/// Elements in one answer; `next` says where the next one goes on.
pub const MAX_ELEMENTS: usize = 1_000;
/// Characters of the outline in one answer.
pub const MAX_CHARS: usize = 100_000;

/// Shadow roots and frames between the page and one element; [`HELPERS`] holds the same number.
pub const MAX_CONTEXT: usize = 8;

/// What a ref of an element inside a shadow root or a frame starts with: `@context:` and the way to it as JSON.
pub const CONTEXT: &str = "@context:";

/// One element of a snapshot: where it is and what it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefEntry {
    /// The address of the page the snapshot was taken of.
    pub url: String,
    /// The way to the element: a plain CSS selector, or [`CONTEXT`] and the shadow roots and frames to walk.
    pub selector: String,
    pub role: String,
    pub name: String,
}

/// The refs of one tab. Numbers go up and are never used twice.
#[derive(Debug, Default)]
pub struct RefMap {
    map: HashMap<String, RefEntry>,
    last: u64,
}

impl RefMap {
    /// The entry of `id` when it was made for `url`.
    pub fn resolve(&self, id: &str, url: &str) -> Option<&RefEntry> {
        self.map.get(id).filter(|entry| entry.url == url)
    }

    fn allocate(&mut self, entry: RefEntry) -> String {
        self.last += 1;
        let id = format!("e{}", self.last);
        self.map.insert(id.clone(), entry);
        id
    }
}

/// Why a script did not do what it was asked.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The page is at this other address.
    Conflict(String),
    NotFound(String),
    Failed(String),
}

const STALE: &str = "the element is gone or changed: take a new snapshot";

/// A text as a JavaScript string literal, so no text of a call can leave its string.
pub fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The `value` of a script's answer, or why there is none.
pub fn answer(result: &Value) -> Result<Value, Refusal> {
    let url = result.get("url").and_then(Value::as_str);
    let ok = result.get("ok").and_then(Value::as_bool);
    let (Some(url), Some(ok)) = (url, ok) else {
        return Err(Refusal::Failed("the page gave no answer".to_owned()));
    };
    if ok {
        return Ok(result.get("value").cloned().unwrap_or(Value::Null));
    }
    Err(match result.get("error").and_then(Value::as_str).unwrap_or("the script failed") {
        "conflict" => Refusal::Conflict(url.to_owned()),
        "not_found" => Refusal::NotFound(STALE.to_owned()),
        "no_option" => Refusal::NotFound("an option is not in the list; nothing was chosen".to_owned()),
        other => Refusal::Failed(other.to_owned()),
    })
}

/// Role, name and visibility, the same for a snapshot and for an action that checks its element again.
const HELPERS: &str = r#"
  const MAX_CONTEXT = 8;
  const norm = (s) => String(s || '').replace(/\s+/g, ' ').trim();
  const parts = new Set(['main', 'article', 'navigation', 'region']);
  const done = (value) => ({ url, ok: true, error: null, value });
  const fail = (error) => ({ url, ok: false, error, value: null });
  const textRoles = new Set(['textbox', 'searchbox', 'combobox', 'spinbutton']);
  const visible = (el) => {
    const view = el.ownerDocument.defaultView;
    if (!view) return false;
    const style = view.getComputedStyle(el);
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0 && style.display !== 'none' && style.visibility !== 'hidden'
      && parseFloat(style.opacity || '1') > 0.01;
  };
  // A grant is for the named page. A frame belongs to it when it is at that
  // exact address or inherits it (about:blank and about:srcdoc do); anything
  // else is another origin or another page, and is never entered.
  const childFrame = (host) => {
    if (!['iframe', 'frame'].includes(host.localName)) return null;
    let doc = null;
    try { doc = host.contentDocument; } catch (e) { return null; }
    if (!doc || !doc.body) return null;
    let href = '';
    try { href = doc.location.href; } catch (e) { return null; }
    return href === url || href === 'about:srcdoc' || href === 'about:blank' ? doc : null;
  };
  // The element of a context ref: every shadow root and frame on the way is
  // found again, the frame must still be at the address the snapshot saw, and
  // only the last step picks the element.
  const inContext = (encoded) => {
    let parsed = null;
    try { parsed = JSON.parse(encoded); } catch (e) { return null; }
    if (!parsed || !Array.isArray(parsed.chain) || parsed.chain.length > MAX_CONTEXT) return null;
    if (typeof parsed.selector !== 'string') return null;
    let root = document;
    for (const step of parsed.chain) {
      if (!step || typeof step.host !== 'string') return null;
      const el = root.querySelector(step.host);
      if (!el) return null;
      if (step.kind === 'shadow') {
        root = el.shadowRoot;
        if (!root) return null;
      } else if (step.kind === 'frame') {
        root = childFrame(el);
        if (!root || root.location.href !== step.address || !visible(el)) return null;
      } else return null;
    }
    return root.querySelector(parsed.selector);
  };
  const roleOf = (el) => {
    const explicit = norm(el.getAttribute('role')).toLowerCase().split(' ')[0];
    if (explicit) return explicit;
    const tag = el.tagName.toLowerCase();
    if (tag === 'button' || tag === 'summary') return 'button';
    if (tag === 'a') return el.hasAttribute('href') ? 'link' : '';
    if (tag === 'input') {
      const type = String(el.getAttribute('type') || 'text').toLowerCase();
      if (type === 'hidden') return '';
      if (type === 'checkbox' || type === 'radio') return type;
      if (['submit', 'button', 'reset', 'image'].includes(type)) return 'button';
      if (type === 'range') return 'slider';
      if (type === 'number') return 'spinbutton';
      if (type === 'search') return 'searchbox';
      return 'textbox';
    }
    if (tag === 'textarea') return 'textbox';
    if (tag === 'select') return el.multiple || el.size > 1 ? 'listbox' : 'combobox';
    if (/^h[1-6]$/.test(tag)) return 'heading';
    if (tag === 'li') return 'listitem';
    if (tag === 'td') return 'cell';
    if (tag === 'th') return 'columnheader';
    if (tag === 'nav') return 'navigation';
    if (tag === 'main' || tag === 'article') return tag;
    if (tag === 'section' && el.hasAttribute('aria-label')) return 'region';
    if (el.isContentEditable && !(el.parentElement && el.parentElement.isContentEditable)) return 'textbox';
    return '';
  };
  // A text field is named by its label, never by its value.
  const nameOf = (el, role) => {
    const aria = norm(el.getAttribute('aria-label'));
    if (aria) return aria;
    const by = norm(el.getAttribute('aria-labelledby'));
    if (by) {
      const scope = el.getRootNode();
      const find = (id) => (scope.getElementById ? scope.getElementById(id) : null)
        || el.ownerDocument.getElementById(id);
      const text = norm(by.split(' ').map(find).filter(Boolean).map((n) => n.textContent).join(' '));
      if (text) return text;
    }
    const tag = el.tagName.toLowerCase();
    const type = String(el.getAttribute('type') || '').toLowerCase();
    if (tag === 'input' && ['submit', 'button', 'reset'].includes(type)) return norm(el.value) || type;
    if (tag === 'input' && type === 'image') return norm(el.getAttribute('alt'));
    if (tag === 'input' || tag === 'textarea' || tag === 'select') {
      const label = el.labels ? norm(Array.from(el.labels).map((l) => l.textContent).join(' ')) : '';
      return label || norm(el.getAttribute('placeholder')) || norm(el.getAttribute('title'));
    }
    const title = norm(el.getAttribute('title'));
    if (title || textRoles.has(role)) return title;
    const text = norm(el.innerText || el.textContent);
    // A part of the page is named by its start only: the elements in it carry the text.
    return parts.has(role) && text.length > 120 ? `${text.slice(0, 120)}…` : text;
  };
"#;

/// A script for the page at `url`: nothing is read or done at another address.
fn script(url: &str, body: &str) -> String {
    format!(
        "(() => {{\n  const url = location.href;\n  if (url !== {expected}) return {{ url, ok: false, error: \
         'conflict', value: null }};\n{HELPERS}\n  try {{\n{body}\n  }} catch (e) {{ return fail(String((e && \
         e.message) || e)); }}\n}})()",
        expected = js_string(url)
    )
}

/// A script on the element of a ref, when it still has the role and the name of the snapshot.
fn on_element(target: &RefEntry, body: &str) -> String {
    let locate = match target.selector.strip_prefix(CONTEXT) {
        Some(encoded) => format!("inContext({})", js_string(encoded)),
        None => format!("document.querySelector({})", js_string(&target.selector)),
    };
    script(
        &target.url,
        &format!(
            "    const el = {locate};\n    if (!el || roleOf(el) !== {role} || \
             nameOf(el, {role}) !== {name}) return fail('not_found');\n    const realm = \
             el.ownerDocument.defaultView;\n    if (!realm) return fail('the element is in no window');\n{body}",
            role = js_string(&target.role),
            name = js_string(&target.name),
        ),
    )
}

/// The outline of the page at `url` from the element `from` on; with `full` also headings, list items, cells and
/// named regions.
pub fn snapshot_script(url: &str, full: bool, from: usize) -> String {
    script(
        url,
        &format!(
            r#"    const full = {full};
    const actRoles = new Set(['button', 'link', 'textbox', 'checkbox', 'radio', 'combobox', 'listbox', 'menuitem',
      'menuitemcheckbox', 'menuitemradio', 'option', 'searchbox', 'slider', 'spinbutton', 'switch', 'tab', 'treeitem']);
    const contentRoles = new Set(['heading', 'cell', 'gridcell', 'columnheader', 'rowheader', 'listitem', 'article',
      'region', 'main', 'navigation']);
    const path = (el, ids) => {{
      const parts = [];
      for (let cur = el; cur && cur.nodeType === 1; cur = cur.parentElement) {{
        const tag = cur.tagName.toLowerCase();
        if (ids && cur.id) {{ parts.unshift('#' + CSS.escape(cur.id)); break; }}
        const parent = cur.parentNode;
        const same = parent ? Array.from(parent.children).filter((n) => n.tagName === cur.tagName) : [];
        parts.unshift(same.length > 1 ? tag + ':nth-of-type(' + (same.indexOf(cur) + 1) + ')' : tag);
      }}
      return parts.join(' > ');
    }};
    // A selector is kept only when it leads to exactly this element; a repeated id falls back to the full path.
    const selectorOf = (el) => [path(el, true), path(el, false)].find((s) => el.getRootNode().querySelector(s) === el);
    const entries = [];
    const documents = [document];
    let more = false;
    let seen = 0;
    // A stack, so a deep page cannot run the script out of stack, and every element carries the way to it.
    // The oldest step is popped last, which keeps the order of the page.
    const pending = document.body ? [[document.body, 0, []]] : [];
    while (pending.length && !more) {{
      const [el, level, chain] = pending.pop();
      if (el.getAttribute('aria-hidden') === 'true') continue;
      let next = level;
      const role = roleOf(el);
      if (role && (actRoles.has(role) || (full && contentRoles.has(role))) && visible(el)) {{
        const name = nameOf(el, role);
        const selector = (actRoles.has(role) || name) ? selectorOf(el) : null;
        if (selector) {{
          if (entries.length === {MAX_ELEMENTS}) {{ more = true; break; }}
          if (seen >= {from}) {{
            const where = chain.length ? "{CONTEXT}" + JSON.stringify({{ chain, selector }}) : selector;
            entries.push({{ selector: where, role, name, level }});
          }}
          seen += 1;
          next = level + 1;
        }}
      }}
      for (const child of Array.from(el.children).reverse()) pending.push([child, next, chain]);
      if (chain.length === MAX_CONTEXT) continue;
      const shadow = el.shadowRoot;
      const frame = childFrame(el);
      if (!shadow && !frame) continue;
      const host = selectorOf(el);
      if (!host) continue;
      if (shadow) {{
        const way = chain.concat({{ kind: 'shadow', host }});
        for (const child of Array.from(shadow.children).reverse()) pending.push([child, next, way]);
      }} else if (visible(el)) {{
        // A frame that is not visible is not read, and neither is one at another address.
        const way = chain.concat({{ kind: 'frame', address: frame.location.href, host }});
        documents.push(frame);
        pending.push([frame.body, next, way]);
      }}
    }}
    // The text of the page is the text of its own documents only: no other origin is ever read.
    const text = seen ? '' : norm(documents.map((doc) => (doc.body ? doc.body.innerText : '')).filter(Boolean).join(' '));
    return done({{ title: norm(document.title), loading: document.readyState !== 'complete', text, entries, more }});"#
        ),
    )
}

/// Turns the answer of [`snapshot_script`] into the result of `web.snapshot` and gives every element a new ref.
///
/// `next` is the element the next answer starts with, `null` when this one reaches the end of the page.
pub fn snapshot_result(result: &Value, from: usize, refs: &mut RefMap) -> Result<Value, Refusal> {
    let value = answer(result)?;
    let url = result.get("url").and_then(Value::as_str).unwrap_or_default();
    let text_of = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
    let mut cut = value.get("more").and_then(Value::as_bool).unwrap_or(false);
    let mut lines = Vec::new();
    let mut chars = 0;
    let mut next = from;
    for entry in value.get("entries").and_then(Value::as_array).into_iter().flatten() {
        let field = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
        let (selector, role, name) = (field("selector"), field("role"), field("name"));
        if selector.is_empty() || role.is_empty() {
            next += 1;
            continue;
        }
        let level = entry.get("level").and_then(Value::as_u64).unwrap_or(0);
        let indent = "  ".repeat(usize::try_from(level).unwrap_or(0).min(64));
        let shown = if name.is_empty() { String::new() } else { format!(" \"{}\"", name.replace('"', "'")) };
        // The id is known only after the line fits, so its length is counted at most.
        let length = indent.len() + role.chars().count() + shown.chars().count() + 24;
        if chars > 0 && chars + length > MAX_CHARS {
            cut = true;
            break;
        }
        let entry = RefEntry {
            url: url.to_owned(),
            selector: selector.to_owned(),
            role: role.to_owned(),
            name: name.to_owned(),
        };
        let id = refs.allocate(entry);
        let line = format!("{indent}- {role}{shown} [ref={id}]");
        chars += line.chars().count() + 1;
        lines.push(line);
        next += 1;
    }
    let text = if lines.is_empty() { text_of("text").to_owned() } else { lines.join("\n") };
    let loading = value.get("loading").and_then(Value::as_bool).unwrap_or(false);
    let next = cut.then_some(next);
    Ok(json!({ "url": url, "title": text_of("title"), "loading": loading, "text": text, "cut": cut, "next": next }))
}

/// Scrolls the element into view and clicks it, twice with a `dblclick` for `double`.
pub fn click_script(target: &RefEntry, double: bool) -> String {
    on_element(
        target,
        &format!(
            r"    el.scrollIntoView({{ block: 'center', inline: 'center' }});
    const rect = el.getBoundingClientRect();
    const opts = {{ bubbles: true, cancelable: true, view: realm, clientX: rect.left + rect.width / 2,
      clientY: rect.top + rect.height / 2 }};
    const once = (detail) => {{
      el.dispatchEvent(new realm.PointerEvent('pointerdown', opts));
      el.dispatchEvent(new realm.MouseEvent('mousedown', {{ ...opts, detail }}));
      el.dispatchEvent(new realm.PointerEvent('pointerup', opts));
      el.dispatchEvent(new realm.MouseEvent('mouseup', {{ ...opts, detail }}));
      el.click();
    }};
    once(1);
    if ({double}) {{ once(2); el.dispatchEvent(new realm.MouseEvent('dblclick', {{ ...opts, detail: 2 }})); }}
    return done({{}});"
        ),
    )
}

/// Sets the text of a field with the events of typing. An element that takes no text fails.
pub fn fill_script(target: &RefEntry, text: &str) -> String {
    on_element(
        target,
        &format!(
            r"    const text = {text};
    const noText = ['checkbox', 'radio', 'submit', 'button', 'reset', 'image', 'file', 'hidden', 'range', 'color'];
    const field = el instanceof realm.HTMLTextAreaElement
      || (el instanceof realm.HTMLInputElement && !noText.includes(String(el.type).toLowerCase()));
    if (!field && !el.isContentEditable) return fail('the element takes no text');
    if (el.disabled || el.readOnly) return fail('the field cannot be changed');
    el.focus();
    if (field) {{
      const proto = el instanceof realm.HTMLTextAreaElement ? realm.HTMLTextAreaElement.prototype : realm.HTMLInputElement.prototype;
      const setter = Object.getOwnPropertyDescriptor(proto, 'value');
      if (setter && setter.set) setter.set.call(el, text); else el.value = text;
    }} else {{
      el.textContent = text;
    }}
    el.dispatchEvent(new realm.InputEvent('input', {{ bubbles: true, inputType: 'insertText', data: text }}));
    el.dispatchEvent(new realm.Event('change', {{ bubbles: true }}));
    return done({{}});",
            text = js_string(text)
        ),
    )
}

/// Keep the expression inside a JSON string until the page address has matched.
/// A syntax error in the expression must not change the outer address check.
pub fn evaluate_script(url: &str, source: &str) -> String {
    script(
        url,
        &format!(
            r"    const value = (0, eval)({});
    if (value && typeof value.then === 'function') return fail('asynchronous results are not supported');
    const json = JSON.stringify(value === undefined ? null : value);
    if (!json || json.length > 262144) return fail('the script result is not bounded JSON');
    return done(JSON.parse(json));",
            js_string(source)
        ),
    )
}

/// A DOM rendering using the current viewport. No screen capture permission
/// or access to pixels belonging to another application is needed.
pub fn screenshot_script(url: &str) -> String {
    script(url, include_str!("viewport.js"))
}

/// Only the names visible to the document are exposed. Session values and
/// HttpOnly cookies are not part of this interface.
pub fn cookies_script(url: &str) -> String {
    script(
        url,
        r"    const names = document.cookie.split(';').map(c => c.trim().split('=')[0]).filter(Boolean);
    return done({names: [...new Set(names)]});",
    )
}

/// Expire a host-only root cookie. No domain, path or attribute is caller-supplied.
pub fn delete_cookie_script(url: &str, name: &str) -> Option<String> {
    if name.is_empty() || name.len() > 256 || !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c)) {
        return None;
    }
    Some(script(
        url,
        &format!(
            r"    const name = {};
    document.cookie = name + '=; Path=/; Max-Age=0; SameSite=Lax' + (location.protocol === 'https:' ? '; Secure' : '');
    return done({{visible: document.cookie.split(';').some(c => c.trim().startsWith(name + '='))}});",
            js_string(name)
        ),
    ))
}

/// Sets one file on a file input and dispatches the usual input and change events.
pub fn upload_script(target: &RefEntry, name: &str, bytes: &[u8]) -> String {
    let data = serde_json::to_string(bytes).unwrap_or_else(|_| "[]".to_owned());
    on_element(
        target,
        &format!(
            r"    if (!(el instanceof realm.HTMLInputElement) || el.type.toLowerCase() !== 'file') return fail('the element is not a file input');
    if (el.disabled) return fail('the field cannot be changed');
    const transfer = new realm.DataTransfer();
    transfer.items.add(new realm.File([new Uint8Array({data})], {name}));
    el.files = transfer.files;
    el.dispatchEvent(new realm.Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new realm.Event('change', {{ bubbles: true }}));
    return done({{}});",
            name = js_string(name)
        ),
    )
}

/// A key on the element. `Enter` in a field of a form sends the form when the page did not stop the key.
pub fn press_script(target: &RefEntry, key: &str) -> String {
    on_element(
        target,
        &format!(
            r"    const key = {key};
    el.focus();
    const opts = {{ key, bubbles: true, cancelable: true }};
    const go = el.dispatchEvent(new realm.KeyboardEvent('keydown', opts));
    el.dispatchEvent(new realm.KeyboardEvent('keyup', opts));
    if (go && key === 'Enter' && el instanceof realm.HTMLInputElement && el.form) el.form.requestSubmit();
    return done({{}});",
            key = js_string(key)
        ),
    )
}

/// Chooses the options of a list by value or text; nothing is chosen when one is not there.
pub fn select_script(target: &RefEntry, values: &[String]) -> String {
    let wanted: Vec<String> = values.iter().map(|value| js_string(value)).collect();
    on_element(
        target,
        &format!(
            r"    if (!(el instanceof realm.HTMLSelectElement)) return fail('the element is not a list');
    const wanted = [{wanted}];
    const options = Array.from(el.options);
    const chosen = wanted.map((w) => options.find((o) => o.value === w || o.textContent.trim() === w));
    if (chosen.some((o) => !o)) return fail('no_option');
    if (!el.multiple && chosen.length > 1) return fail('the list takes one option');
    for (const option of options) option.selected = chosen.includes(option);
    el.dispatchEvent(new realm.Event('input', {{ bubbles: true }}));
    el.dispatchEvent(new realm.Event('change', {{ bubbles: true }}));
    return done({{}});",
            wanted = wanted.join(", ")
        ),
    )
}

/// Scrolls the element of `target`, else the page, by `dx` and `dy`; an element alone comes into view.
pub fn scroll_script(url: &str, target: Option<&RefEntry>, dx: i64, dy: i64) -> String {
    match target {
        Some(target) if dx == 0 && dy == 0 => {
            on_element(target, "    el.scrollIntoView({ block: 'center', inline: 'center' });\n    return done({});")
        }
        Some(target) => on_element(target, &format!("    el.scrollBy({dx}, {dy});\n    return done({{}});")),
        None => script(url, &format!("    window.scrollBy({dx}, {dy});\n    return done({{}});")),
    }
}

/// One look for `web.wait`: `true` once an element of `selector` is visible, without one once the page has loaded.
pub fn wait_script(url: &str, selector: Option<&str>) -> String {
    match selector {
        Some(selector) => script(
            url,
            &format!(
                "    const found = Array.from(document.querySelectorAll({})).some(visible);\n    return done(found);",
                js_string(selector)
            ),
        ),
        None => script(url, "    return done(document.readyState === 'complete');"),
    }
}

/// What `web.get` reads: `text`, `value`, `attribute` (with `attribute`), `visible`, `enabled` or `checked`.
/// `None` for another word or `attribute` without a name.
pub fn get_script(target: &RefEntry, what: &str, attribute: Option<&str>) -> Option<String> {
    const SECRET: &str = "if (el instanceof realm.HTMLInputElement && String(el.type).toLowerCase() === 'password') \
                          return fail('the value of a password field is never given');\n    ";
    let body = match what {
        "text" => "    return done(String(el.innerText || el.textContent || ''));".to_owned(),
        "value" => format!("    {SECRET}return done(el.value === undefined ? null : String(el.value));"),
        "attribute" => {
            let name = js_string(attribute?);
            format!(
                "    if ({name}.toLowerCase() === 'value') {{ {SECRET}}}\n    return done(el.getAttribute({name}));"
            )
        }
        "visible" => "    return done(visible(el));".to_owned(),
        "enabled" => "    return done(!el.disabled);".to_owned(),
        "checked" => "    return done(!!el.checked);".to_owned(),
        _ => return None,
    };
    Some(on_element(target, &body))
}

#[cfg(test)]
#[path = "automation_tests.rs"]
mod tests;
