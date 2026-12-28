// Refuses in the page what the proxy cannot see, and hides what the rules hide. The app answers each question.
(() => {
  if (window.top !== window || !window.ipc || window.__olivineBlock) return;
  const post = window.ipc.postMessage.bind(window.ipc);
  const send = (message) => post(JSON.stringify(message));
  const waiting = new Map();
  let next = 0;

  const ask = (address, type) => {
    let url;
    try {
      url = new URL(address, document.baseURI);
    } catch {
      return Promise.resolve(false);
    }
    if (!/^(https?|wss?):$/.test(url.protocol)) return Promise.resolve(false);
    return new Promise((done) => {
      const id = ++next;
      waiting.set(id, done);
      send({ k: 'ask', id, url: url.href, type });
      // A page must not hang on an app that gives no answer.
      setTimeout(() => waiting.delete(id) && done(false), 3000);
    });
  };

  const sheet = new CSSStyleSheet();
  const hidden = new Set();
  Object.defineProperty(window, '__olivineBlock', {
    value: Object.freeze({
      answer(id, refused) {
        const done = waiting.get(id);
        waiting.delete(id);
        if (done) done(refused);
      },
      hide(selectors) {
        for (const selector of selectors) {
          if (hidden.has(selector)) continue;
          hidden.add(selector);
          // One rule each: a selector the web view does not know spoils only itself.
          try {
            sheet.insertRule(`${selector}{display:none!important}`, sheet.cssRules.length);
          } catch {}
        }
        if (!document.adoptedStyleSheets.includes(sheet)) {
          document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
        }
      },
    }),
  });

  const nativeFetch = window.fetch;
  window.fetch = function (input, init) {
    const address = input instanceof Request ? input.url : String(input);
    return ask(address, 'xmlhttprequest').then((refused) =>
      refused ? Promise.reject(new TypeError('Load failed')) : nativeFetch.call(window, input, init),
    );
  };

  const xhr = XMLHttpRequest.prototype;
  const nativeOpen = xhr.open;
  const nativeSend = xhr.send;
  const opened = new WeakMap();
  xhr.open = function (method, address, ...rest) {
    opened.set(this, { address: String(address), later: rest[0] !== false });
    return nativeOpen.call(this, method, address, ...rest);
  };
  xhr.send = function (body) {
    const request = opened.get(this);
    // A request that waits for its answer cannot wait for the app.
    if (!request || !request.later) return nativeSend.call(this, body);
    ask(request.address, 'xmlhttprequest').then((refused) => {
      if (opened.get(this) !== request || this.readyState !== 1) return;
      if (!refused) return nativeSend.call(this, body);
      this.dispatchEvent(new ProgressEvent('error'));
      this.dispatchEvent(new ProgressEvent('loadend'));
    });
  };

  const nativeBeacon = navigator.sendBeacon?.bind(navigator);
  if (nativeBeacon) {
    navigator.sendBeacon = (address, data) => {
      ask(address, 'ping').then((refused) => refused || nativeBeacon(address, data));
      return true;
    };
  }

  const types = {
    SCRIPT: 'script',
    IMG: 'image',
    IFRAME: 'subdocument',
    SOURCE: 'media',
    VIDEO: 'media',
    AUDIO: 'media',
    EMBED: 'object',
    LINK: 'stylesheet',
  };
  // The address an element waits to get.
  const held = new WeakMap();
  const nativeSet = Element.prototype.setAttribute;
  const hold = (element, value, apply) => {
    const ticket = { value: String(value) };
    held.set(element, ticket);
    ask(ticket.value, types[element.tagName]).then((refused) => {
      if (held.get(element) !== ticket) return;
      held.delete(element);
      if (refused) element.dispatchEvent(new Event('error'));
      else apply();
    });
  };
  const guard = (kind, name) => {
    const property = kind && Object.getOwnPropertyDescriptor(kind.prototype, name);
    if (!property?.set) return;
    Object.defineProperty(kind.prototype, name, {
      ...property,
      get() {
        return held.get(this)?.value ?? property.get.call(this);
      },
      set(value) {
        hold(this, value, () => property.set.call(this, value));
      },
    });
  };
  for (const kind of [HTMLScriptElement, HTMLImageElement, HTMLIFrameElement, HTMLSourceElement, HTMLMediaElement, HTMLEmbedElement]) {
    guard(kind, 'src');
  }
  guard(HTMLLinkElement, 'href');
  Element.prototype.setAttribute = function (name, value) {
    const wanted = this.tagName === 'LINK' ? 'href' : 'src';
    if (types[this.tagName] && String(name).toLowerCase() === wanted) {
      return hold(this, value, () => nativeSet.call(this, name, value));
    }
    return nativeSet.call(this, name, value);
  };

  addEventListener(
    'error',
    (event) => {
      const element = event.target;
      const type = element && types[element.tagName];
      const address = type && (element.currentSrc || element.src || element.href);
      if (address) send({ k: 'failed', url: address, type });
    },
    true,
  );

  const classes = new Set();
  const ids = new Set();
  let newClasses = [];
  let newIds = [];
  let due = 0;
  const look = (element) => {
    if (element.id && !ids.has(element.id)) {
      ids.add(element.id);
      newIds.push(element.id);
    }
    for (const name of element.classList) {
      if (!classes.has(name)) {
        classes.add(name);
        newClasses.push(name);
      }
    }
  };
  const tell = () => {
    due = 0;
    if (newClasses.length || newIds.length) send({ k: 'names', classes: newClasses, ids: newIds });
    newClasses = [];
    newIds = [];
  };
  new MutationObserver((changes) => {
    for (const change of changes) {
      if (change.type === 'attributes') look(change.target);
      for (const node of change.addedNodes) {
        if (node.nodeType !== 1) continue;
        look(node);
        node.querySelectorAll('[id],[class]').forEach(look);
      }
    }
    due ||= setTimeout(tell, 100);
  }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['class', 'id'] });

  send({ k: 'start' });
})();
