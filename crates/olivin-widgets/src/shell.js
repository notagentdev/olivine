(() => {
  "use strict";
  // The page around a widget. The app hands it posts through `olivineShell`; it hands the app what the frame says.
  const policy = document.querySelector('meta[http-equiv="Content-Security-Policy"]').content;
  const bridge = document.getElementById("bridge").textContent;
  const toApp = (message) => window.ipc.postMessage(JSON.stringify(message));
  // JSON that cannot end a script or a line inside one.
  const inline = (value) =>
    JSON.stringify(value).replace(/[<>&\u2028\u2029]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
  const attribute = (text) => text.replace(/&/g, "&amp;").replace(/"/g, "&quot;");
  // Only white space and comments may come before a doctype; the widget's stays in front. A comment ends here where the
  // parser ends it (`<!-->`, `--!>` too), so that nothing that runs can hide in front of the policy.
  const DOCTYPE = /^(?:\s|<!--(?!-?>)(?:(?!--!?>)[\s\S])*-->)*<!doctype\s+html\b[^>]*>/i;
  const BASE = "html{font:14px var(--font);color:var(--text);background:var(--background)}body{margin:16px}";

  let frame = null;
  let listening = false;
  let queue = [];
  let look = null;
  let state = null;
  let place = null;

  const toFrame = (message) => {
    if (!frame) return;
    if (listening) frame.contentWindow.postMessage(message, "*");
    else queue.push(message);
  };

  const setPlace = () => {
    if (!frame || !place) return;
    Object.assign(frame.style, {
      left: place.x + "px",
      top: place.y + "px",
      width: place.width + "px",
      height: place.height + "px",
    });
  };

  const open = (html) => {
    if (frame) frame.remove();
    const doctype = DOCTYPE.exec(html);
    const at = doctype ? doctype[0].length : 0;
    const head =
      '<meta http-equiv="Content-Security-Policy" content="' + attribute(policy) + '">' +
      "<script>" + bridge + "(" + inline({ look, state }) + ");</" + "script>" +
      "<style>" + BASE + "</style>";
    frame = document.createElement("iframe");
    frame.setAttribute("sandbox", "allow-scripts");
    frame.srcdoc = html.slice(0, at) + head + html.slice(at);
    listening = false;
    queue = [];
    setPlace();
    document.body.append(frame);
  };

  addEventListener("message", (event) => {
    if (!frame || event.source !== frame.contentWindow) return;
    const message = event.data;
    if (!message || typeof message !== "object" || typeof message.kind !== "string") return;
    if (message.kind === "ready") {
      listening = true;
      for (const queued of queue.splice(0)) frame.contentWindow.postMessage(queued, "*");
      return;
    }
    toApp(message);
  });

  const take = (post) => {
    switch (post.kind) {
      case "open":
        open(post.html);
        break;
      case "look":
        look = post.look;
        document.documentElement.style.background = look.background;
        toFrame({ kind: "look", look });
        break;
      case "state":
        state = post.value;
        toFrame({ kind: "state", value: state });
        break;
      case "settled":
        toFrame({ kind: "settled", id: post.id, error: post.error });
        break;
      case "fetched":
        toFrame({ kind: "fetched", id: post.id, reply: post.reply, error: post.error });
        break;
      case "run":
        if (frame) toFrame({ kind: "run", id: post.id, code: post.code });
        else toApp({ kind: "answer", id: post.id, error: "No widget is open." });
        break;
      case "place":
        place = post;
        setPlace();
        break;
    }
  };

  Object.defineProperty(window, "olivineShell", { value: take });
  toApp({ kind: "ready" });
})();
