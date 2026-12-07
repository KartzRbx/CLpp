// The playground: runs CL++ in the page. The interpreter (clpp-wasm.js, made by
// playground/build_wasm.py) runs in a Web Worker, a fresh instance per run, so
// a program that never ends is stopped after LIMIT_MS without freezing the page.
(function () {
  "use strict";
  const LIMIT_MS = 10000;
  const MAX_OUTPUT = 200000;
  const ui = JSON.parse(document.currentScript.dataset.ui);

  const src = document.getElementById("play-src");
  const out = document.getElementById("play-out");
  const runButton = document.getElementById("play-run");
  const shareButton = document.getElementById("play-share");
  const check = document.getElementById("play-check");
  const status = document.getElementById("play-status");

  // ---------------------------------------------------------------- the worker
  const WORKER = `
let module = null;
function Exit(code) { this.code = code; }
onmessage = async (e) => {
  const m = e.data;
  if (m.wasm) {
    const bytes = Uint8Array.from(atob(m.wasm), (c) => c.charCodeAt(0));
    module = await WebAssembly.compile(bytes);
    postMessage({ ready: true });
    return;
  }
  const dec = new TextDecoder();
  let inst, pending = [], last = Date.now();
  const flush = () => { if (pending.length) { postMessage({ chunks: pending }); pending = []; } last = Date.now(); };
  const env = {
    clpp_write(p, n, error) {
      pending.push([dec.decode(new Uint8Array(inst.exports.memory.buffer, p, n)), !!error]);
      if (Date.now() - last > 50) flush();
    },
    clpp_now: () => Date.now(),
    clpp_exit(code) { throw new Exit(code); },
  };
  const started = performance.now();
  let result;
  try {
    inst = await WebAssembly.instantiate(module, { env });
    const bytes = new TextEncoder().encode(m.source);
    const p = inst.exports.clpp_alloc(bytes.length);
    new Uint8Array(inst.exports.memory.buffer, p, bytes.length).set(bytes);
    result = { code: inst.exports.clpp_run(p, bytes.length, m.check ? 1 : 0) };
  } catch (err) {
    result = err instanceof Exit ? { code: err.code, exit: true } : { code: 1, crash: String(err) };
  }
  flush();
  postMessage({ done: true, ms: performance.now() - started, ...result });
};`;

  let worker = null, ready = false, running = false, timer = 0, shown = 0, queued = null;

  function start() {
    try {
      worker = new Worker(URL.createObjectURL(new Blob([WORKER], { type: "text/javascript" })));
    } catch (e) {
      // Some browsers refuse workers on file:// pages.
      status.textContent = ui.noworker;
      runButton.disabled = true;
      return;
    }
    ready = false;
    worker.onmessage = (e) => {
      const m = e.data;
      if (m.ready) {
        ready = true;
        status.textContent = "";
        if (queued) { const q = queued; queued = null; run(q); }
      } else if (m.chunks) {
        for (const [text, error] of m.chunks) write(text, error);
      } else if (m.done) {
        finish(m);
      }
    };
    worker.postMessage({ wasm: self.CLPP_WASM });
  }

  function write(text, error) {
    if (shown >= MAX_OUTPUT) return;
    if (shown + text.length > MAX_OUTPUT) text = text.slice(0, MAX_OUTPUT - shown) + "\n" + ui.cut + "\n";
    shown += text.length;
    const last = out.lastChild;
    if (last && last.dataset.error === String(error)) {
      last.textContent += text;
    } else {
      const span = document.createElement("span");
      span.dataset.error = String(error);
      if (error) span.className = "play-err";
      span.textContent = text;
      out.appendChild(span);
    }
  }

  function finish(m) {
    clearTimeout(timer);
    running = false;
    runButton.disabled = false;
    const seconds = (m.ms / 1000).toFixed(m.ms < 1000 ? 3 : 2);
    if (m.crash) write((/call stack/i.test(m.crash) ? ui.stack : ui.crash + " " + m.crash) + "\n", true);
    status.textContent = m.exit
      ? ui.exited.replace("{code}", m.code).replace("{s}", seconds)
      : (m.code === 0 ? ui.finished : ui.failed).replace("{s}", seconds);
    if (!out.firstChild) out.textContent = "";
  }

  function run(source) {
    if (running) return;
    if (!ready) { queued = source; status.textContent = ui.loading; return; }
    out.textContent = "";
    shown = 0;
    running = true;
    runButton.disabled = true;
    status.textContent = ui.running;
    worker.postMessage({ source, check: check.checked });
    timer = setTimeout(() => {
      worker.terminate();
      write("\n" + ui.timeout.replace("{s}", LIMIT_MS / 1000) + "\n", true);
      running = false;
      runButton.disabled = false;
      status.textContent = ui.stopped;
      start();
    }, LIMIT_MS);
  }

  // ---------------------------------------------------------------- the editor
  // The program: a shared link (#code=...), an example's "Try it", or the last one.
  function fromHash() {
    const m = /^#code=(.*)$/.exec(location.hash);
    if (!m) return null;
    try {
      const b64 = m[1].replace(/-/g, "+").replace(/_/g, "/");
      return new TextDecoder().decode(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
    } catch (e) { return null; }
  }
  function stored(key) { try { return sessionStorage.getItem(key); } catch (e) { return null; } }
  const tried = stored("clpp-try");
  try { sessionStorage.removeItem("clpp-try"); } catch (e) {}
  const initial = fromHash() || tried || stored("clpp-play");
  if (initial) src.value = initial;
  src.addEventListener("input", () => { try { sessionStorage.setItem("clpp-play", src.value); } catch (e) {} });

  src.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      run(src.value);
    } else if (e.key === "Tab" && !e.shiftKey) {
      e.preventDefault();
      src.setRangeText("    ", src.selectionStart, src.selectionEnd, "end");
    }
  });
  runButton.onclick = () => run(src.value);
  shareButton.onclick = () => {
    const bytes = new TextEncoder().encode(src.value);
    let bin = "";
    for (const b of bytes) bin += String.fromCharCode(b);
    const code = btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
    history.replaceState(null, "", "#code=" + code);
    const was = shareButton.textContent;
    navigator.clipboard.writeText(location.href).then(
      () => { shareButton.textContent = ui.copied; setTimeout(() => (shareButton.textContent = was), 1200); },
      () => {}
    );
  };

  status.textContent = ui.loading;
  start();
  if (tried) run(src.value);
})();
