(function (initial) {
  "use strict";
  // Runs in the widget's frame before anything of the widget. It talks to its parent window, the shell, only.
  const ERROR_MAX = 2000;
  const SEND_MAX = 65536;
  const post = (message) => { try { parent.postMessage(message, "*"); } catch (_) {} };

  // The policy does not reach WebRTC, which could talk to the network.
  for (const name of ["RTCPeerConnection", "webkitRTCPeerConnection"]) Object.defineProperty(window, name, { value: undefined });

  // Errors.
  const describe = (value) => {
    try {
      if (typeof value === "string") return value;
      // A DOMException, for one, is no Error everywhere, and JSON would make "{}" of it.
      if (!(value instanceof Error) && value && typeof value.message === "string") return String(value.name || "Error") + ": " + value.message;
      if (value instanceof Error) {
        // JavaScriptCore's stack has no message, V8's begins with it.
        const head = String(value);
        const stack = String(value.stack || "");
        return stack.startsWith(head) ? stack : stack ? head + "\n" + stack : head;
      }
      return JSON.stringify(value);
    } catch (_) {
      return String(value);
    }
  };
  const error = (values) => post({ kind: "error", text: values.map(describe).join(" ").slice(0, ERROR_MAX) });
  const consoleError = console.error;
  console.error = (...values) => { error(values); consoleError.apply(console, values); };
  // WebKit gives an uncaught error in a frame of its own origin as "Script error." only. An error thrown in a callback
  // is caught here, where its text is known, and thrown on; its "Script error." is then not told twice.
  let caught = 0;
  // A script that does not parse is parsed again here, where the reason can be read.
  const diagnose = (message) => {
    for (const script of document.currentScript ? [document.currentScript] : document.scripts) {
      if (script.type && script.type !== "text/javascript") continue;
      try { new Function(script.text); } catch (thrown) { return describe(thrown); }
    }
    return message + " A script threw while the widget loaded; the browser does not tell what.";
  };
  addEventListener("error", (event) => {
    if (event.error) error([event.error]);
    else if (caught > 0) caught -= 1;
    else error([diagnose(event.message)]);
  });
  const guarded = new WeakMap();
  const guard = (callback) => {
    if (typeof callback !== "function") return callback;
    if (!guarded.has(callback)) {
      guarded.set(callback, function (...values) {
        try {
          return callback.apply(this, values);
        } catch (thrown) {
          error([thrown]);
          caught += 1;
          throw thrown;
        }
      });
    }
    return guarded.get(callback);
  };
  for (const name of ["setTimeout", "setInterval", "requestAnimationFrame", "queueMicrotask"]) {
    const original = window[name];
    window[name] = function (callback, ...rest) { return original.call(this, guard(callback), ...rest); };
  }
  const events = EventTarget.prototype;
  const add = events.addEventListener;
  const remove = events.removeEventListener;
  events.addEventListener = function (type, listener, ...rest) { return add.call(this, type, guard(listener), ...rest); };
  events.removeEventListener = function (type, listener, ...rest) {
    return remove.call(this, type, (typeof listener === "function" && guarded.get(listener)) || listener, ...rest);
  };
  for (const prototype of [HTMLElement.prototype, SVGElement.prototype, Document.prototype, window]) {
    for (const name of Object.getOwnPropertyNames(prototype)) {
      const property = name.startsWith("on") && Object.getOwnPropertyDescriptor(prototype, name);
      if (!property || !property.set || !property.configurable) continue;
      Object.defineProperty(prototype, name, {
        get: property.get,
        set(callback) { property.set.call(this, guard(callback)); },
        configurable: true,
        enumerable: property.enumerable,
      });
    }
  }
  addEventListener("unhandledrejection", (event) => error([event.reason || "A promise was rejected"]));
  addEventListener("securitypolicyviolation", (event) => error(["Blocked:", event.violatedDirective, event.blockedURI || ""]));

  // The look: CSS variables on the root, changed in place.
  const root = document.documentElement;
  const look = (value) => {
    if (!value) return;
    const names = ["background", "surface", "control", "border", "text", "text_muted", "accent", "error"];
    for (const name of names) root.style.setProperty("--" + name.replace("_", "-"), String(value[name] || ""));
    const font = value.font ? JSON.stringify(String(value.font)) + ", " : "";
    root.style.setProperty("--font", font + "system-ui, sans-serif");
    root.style.colorScheme = value.dark ? "dark" : "light";
  };
  look(initial.look);

  // The state: what the app saved, with the changes that wait for their answer on top.
  const isObject = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
  const equal = (a, b) => {
    if (a === b) return true;
    if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((item, at) => equal(item, b[at]));
    if (!isObject(a) || !isObject(b)) return false;
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length && keys.every((key) => key in b && equal(a[key], b[key]));
  };
  const diff = (before, after, path, ops) => {
    for (const key of Object.keys(after)) {
      const was = before[key];
      const now = after[key];
      if (now === undefined) continue;
      if (isObject(was) && isObject(now)) diff(was, now, path.concat(key), ops);
      else if (!(key in before) || !equal(was, now)) ops.push({ set: path.concat(key), to: JSON.parse(JSON.stringify(now)) });
    }
    for (const key of Object.keys(before)) {
      if (!(key in after) || after[key] === undefined) ops.push({ delete: path.concat(key) });
    }
    return ops;
  };
  // As `States::change` of the app: `false` when an op does not fit.
  const applyOp = (state, op) => {
    const path = op.set || op.delete;
    if (!Array.isArray(path) || path.length === 0) return false;
    let at = state;
    for (const key of path.slice(0, -1)) {
      if (!Object.hasOwn(at, key)) {
        if (op.delete) return true;
        at[key] = {};
      }
      at = at[key];
      if (!isObject(at)) return false;
    }
    const last = path[path.length - 1];
    if (op.set) at[last] = op.to;
    else delete at[last];
    return true;
  };
  const apply = (state, ops) => ops.every((op) => applyOp(state, op));
  const copy = (value) => JSON.parse(JSON.stringify(value));

  let saved = isObject(initial.state) ? initial.state : undefined;
  let shown;
  const waiting = []; // { id, ops }
  const watchers = new Set();
  const loaded = [];
  const answers = new Map(); // id → { resolve, reject }
  // Not from 0: an answer to the page before, which was loaded anew, must not fit a question of this one.
  let ids = Date.now() * 1000;

  const show = () => {
    if (saved === undefined) return;
    let value = copy(saved);
    for (const change of waiting) {
      const next = copy(value);
      if (apply(next, change.ops)) value = next;
    }
    if (shown !== undefined && equal(shown, value)) return;
    shown = value;
    for (const resolve of loaded.splice(0)) resolve(shown);
    for (const watcher of [...watchers]) {
      try { watcher(shown); } catch (thrown) { console.error(thrown); }
    }
  };

  const get = () => (shown !== undefined ? Promise.resolve(shown) : new Promise((resolve) => loaded.push(resolve)));
  const ask = (message) => new Promise((resolve, reject) => {
    ids += 1;
    answers.set(ids, { resolve, reject });
    post(Object.assign({ id: ids }, message));
  });

  const state = Object.freeze({
    get value() { return shown; },
    get,
    watch(watcher) {
      if (typeof watcher !== "function") throw new TypeError("olivine.state.watch needs a function");
      watchers.add(watcher);
      if (shown !== undefined) {
        try { watcher(shown); } catch (thrown) { console.error(thrown); }
      }
      return () => { watchers.delete(watcher); };
    },
    change(change) {
      if (shown === undefined) return get().then(() => state.change(change));
      const draft = copy(shown);
      let ops;
      try {
        change(draft);
        ops = diff(shown, draft, [], []);
      } catch (thrown) {
        return Promise.reject(thrown);
      }
      if (ops.length === 0) return Promise.resolve();
      const settled = ask({ kind: "change", ops });
      waiting.push({ id: ids, ops });
      show();
      return settled;
    },
  });

  const send = (value) => {
    let json;
    try { json = JSON.stringify(value); } catch (thrown) { return Promise.reject(thrown); }
    if (json === undefined) return Promise.reject(new TypeError("olivine.send: the value is not JSON"));
    if (json.length > SEND_MAX) return Promise.reject(new RangeError("olivine.send: the value is larger than 64 KB"));
    return ask({ kind: "send", value: JSON.parse(json) });
  };

  // An alert is a text or `{title, text, key}`; the app cuts the texts. No text is an error of the caller.
  const alert = (value) => {
    const alert = typeof value === "string" ? { text: value } : value;
    if (!isObject(alert) || typeof alert.text !== "string" || alert.text.trim() === "") {
      return Promise.reject(new TypeError("olivine.alert needs a text or {title, text, key} with a text"));
    }
    const part = (text) => (text == null ? undefined : String(text));
    return ask({ kind: "alert", alert: { title: part(alert.title), text: alert.text, key: part(alert.key) } });
  };
  const background = (on = true) => {
    const settled = ask({ kind: "background", on: !!on });
    // The user may say no: that is no error of the widget, also when it does not wait for the answer.
    settled.catch(() => {});
    return settled;
  };

  // `fetch`: the app does the request, so the page needs no permission of a server and sends no cookie. `data:` and
  // `blob:` stay with the browser's own.
  const FETCH_BODY_MAX = 512 * 1024;
  const nativeFetch = window.fetch.bind(window);
  const base64 = (bytes) => {
    let text = "";
    for (let at = 0; at < bytes.length; at += 8192) text += String.fromCharCode(...bytes.subarray(at, at + 8192));
    return btoa(text);
  };
  window.fetch = async (input, init) => {
    const request = new Request(input, init);
    if (/^(data|blob):/i.test(request.url)) return nativeFetch(request);
    const { signal, method } = request;
    if (signal.aborted) throw signal.reason;
    const body = request.body ? new Uint8Array(await request.arrayBuffer()) : null;
    if (body && body.length > FETCH_BODY_MAX) throw new TypeError("fetch: the body is larger than 512 KB.");
    if (signal.aborted) throw signal.reason;
    const answer = ask({ kind: "fetch", request: { url: request.url, method, headers: [...request.headers], body: body && base64(body) } });
    const id = ids;
    let abort;
    const aborted = new Promise((_, reject) => {
      abort = () => { answers.delete(id); reject(signal.reason); };
      signal.addEventListener("abort", abort);
    });
    let reply;
    try { reply = await Promise.race([answer, aborted]); } finally { signal.removeEventListener("abort", abort); }
    const bytes = Uint8Array.from(atob(reply.body), (c) => c.charCodeAt(0));
    const empty = method === "HEAD" || [204, 205, 304].includes(reply.status);
    const response = new Response(empty ? null : bytes, { status: reply.status, headers: reply.headers });
    Object.defineProperty(response, "url", { value: reply.url });
    return response;
  };

  // Code of the app, the body of an async function.
  const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
  const run = async (id, code) => {
    try {
      const value = await new AsyncFunction(code)();
      const json = value === undefined ? undefined : JSON.stringify(value);
      post({ kind: "answer", id, value: json === undefined ? undefined : JSON.parse(json) });
    } catch (thrown) {
      post({ kind: "answer", id, error: describe(thrown).slice(0, ERROR_MAX) });
    }
  };

  addEventListener("message", (event) => {
    if (event.source !== parent) return;
    const message = event.data;
    if (!message || typeof message !== "object") return;
    if (message.kind === "state" && isObject(message.value)) {
      saved = message.value;
      show();
    } else if (message.kind === "settled") {
      const answer = answers.get(message.id);
      if (!answer) return;
      answers.delete(message.id);
      const at = waiting.findIndex((change) => change.id === message.id);
      if (at >= 0) waiting.splice(at, 1);
      if (message.error == null) answer.resolve();
      else answer.reject(new Error(String(message.error)));
      show();
    } else if (message.kind === "fetched") {
      const answer = answers.get(message.id);
      if (!answer) return;
      answers.delete(message.id);
      if (message.reply && message.error == null) answer.resolve(message.reply);
      else answer.reject(new TypeError(String(message.error || "fetch failed")));
    } else if (message.kind === "look") {
      look(message.look);
    } else if (message.kind === "run" && typeof message.code === "string") {
      run(message.id, message.code);
    }
  });

  // The height of the content: the root box, which shrinks with it.
  let height = -1;
  const measure = () => {
    const next = Math.ceil(root.getBoundingClientRect().height);
    if (next !== height) {
      height = next;
      post({ kind: "height", height });
    }
  };
  new ResizeObserver(measure).observe(root);
  // A hidden page renders seldom and its ResizeObserver waits for that; a change of the document does not.
  new MutationObserver(measure).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });

  // A wheel that nothing in the widget scrolls goes to the app.
  const scrolls = (element, dx, dy) => {
    for (let at = element; at && at.nodeType === 1; at = at.parentElement) {
      const style = getComputedStyle(at);
      const free = (overflow) => overflow === "auto" || overflow === "scroll" || at === document.scrollingElement;
      if (dy && free(style.overflowY) && (dy < 0 ? at.scrollTop > 0 : at.scrollTop + at.clientHeight < at.scrollHeight)) return true;
      if (dx && free(style.overflowX) && (dx < 0 ? at.scrollLeft > 0 : at.scrollLeft + at.clientWidth < at.scrollWidth)) return true;
    }
    return false;
  };
  addEventListener("wheel", (event) => {
    if (!scrolls(event.target, event.deltaX, event.deltaY)) post({ kind: "wheel", dx: event.deltaX, dy: event.deltaY });
  }, { passive: true });

  Object.defineProperty(window, "olivine", { value: Object.freeze({ state, send, alert, background }), enumerable: false });
  show();
  post({ kind: "ready" });
})
