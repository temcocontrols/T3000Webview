/**
 * Pasted clipboard HTML must not run in the drawing view.
 *
 * An operator who copies from another page and pastes into the HVAC drawing gets that
 * page's text/html. The drawing paste path must not execute event handlers embedded in
 * it, and must not let that HTML call the local controller API.
 *
 * These assertions fail while that paste path still parses the HTML with the jQuery
 * constructor. They pass once pasted HTML cannot run script in the page.
 *
 * Run: node test/security/clipboard-html-paste.test.mjs
 *
 * Requires the repo dependencies installed and Chrome (google-chrome or CHROME_PATH).
 *
 * Not covered here: T3Clipboard.PasteIE (only selected for Internet Explorer user agents;
 * the webview is Chromium) and T3Clipboard.OnCBEvent (nothing in the product calls it).
 * Both copies of those methods still share GetHTMLAsObject with the paths this file runs.
 */
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawn } from "node:child_process";
import esbuild from "esbuild";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, "..", "..");
const CONTROLLER_READ = "http://127.0.0.1:9103/api/t3_device/devices";
const CHROME = process.env.CHROME_PATH || "google-chrome";

const assetStub = {
  name: "stub-non-js",
  setup(build) {
    build.onResolve({ filter: /\.(vue|css|scss|sass|svg|png|gif|jpg|jpeg|webp)$/ }, (args) => ({
      path: args.path,
      namespace: "asset-stub",
    }));
    build.onLoad({ filter: /.*/, namespace: "asset-stub" }, () => ({
      contents: "export default {}",
      loader: "js",
    }));
  },
};

function startServer(bundlePath) {
  const bundle = readFileSync(bundlePath);
  const server = createServer((req, res) => {
    const url = new URL(req.url || "/", "http://127.0.0.1");
    if (url.pathname === "/harness.js") {
      res.writeHead(200, { "Content-Type": "text/javascript; charset=utf-8" });
      res.end(bundle);
      return;
    }
    const engine = url.searchParams.get("engine") === "vue" ? "vue" : "react";
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
    res.end(`<!DOCTYPE html><html><head><meta charset="utf-8"></head><body>
<script type="module">
console.log("boot");
import("/harness.js").then(() => console.log("harness evaluated")).catch((error) => {
  console.log("harness import failed " + (error && error.stack || error));
});
</script>
</body></html>`);
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      resolve({ server, port: address.port });
    });
  });
}

function connectCdp(wsUrl) {
  const ws = new WebSocket(wsUrl);
  let nextId = 0;
  const pending = new Map();
  const listeners = [];
  ws.addEventListener("message", (event) => {
    const message = JSON.parse(event.data);
    if (message.id && pending.has(message.id)) {
      const { resolve, reject } = pending.get(message.id);
      pending.delete(message.id);
      if (message.error) reject(new Error(JSON.stringify(message.error)));
      else resolve(message.result);
      return;
    }
    for (const listener of listeners) listener(message);
  });
  const ready = new Promise((resolve, reject) => {
    ws.addEventListener("open", () => resolve());
    ws.addEventListener("error", () => reject(new Error("CDP socket failed")));
  });
  return {
    ready,
    send(method, params = {}, timeoutMs = 8000) {
      const id = ++nextId;
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          pending.delete(id);
          reject(new Error(`CDP timeout ${method}`));
        }, timeoutMs);
        pending.set(id, {
          resolve: (value) => { clearTimeout(timer); resolve(value); },
          reject: (error) => { clearTimeout(timer); reject(error); },
        });
        ws.send(JSON.stringify({ id, method, params }));
      });
    },
    on(listener) {
      listeners.push(listener);
    },
    close() {
      ws.close();
    },
  };
}

async function waitForCdp(port) {
  const deadline = Date.now() + 15000;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json());
      if (version.webSocketDebuggerUrl) return version.webSocketDebuggerUrl;
    } catch (error) {
      lastError = error;
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`Chrome debugging port did not open (${lastError})`);
}

async function runEngine({ browser, port, engine, userAgent }) {
  const { targetId } = await browser.send("Target.createTarget", { url: "about:blank" });
  const { webSocketDebuggerUrl } = await fetch(`http://127.0.0.1:${process.env.__CDP_PORT}/json/list`)
    .then((r) => r.json())
    .then((list) => list.find((item) => item.id === targetId));
  const page = connectCdp(webSocketDebuggerUrl);
  await page.ready;
  const logs = [];
  page.on((message) => {
    if (message.method === "Runtime.exceptionThrown") {
      logs.push("exception " + JSON.stringify(message.params.exceptionDetails).slice(0, 1500));
    }
    if (message.method === "Runtime.consoleAPICalled") {
      const text = (message.params.args || []).map((arg) => arg.value || arg.description || "").join(" ");
      logs.push("console " + text.slice(0, 500));
    }
  });
  await page.send("Page.enable");
  await page.send("Runtime.enable");
  if (userAgent) {
    await page.send("Emulation.setUserAgentOverride", { userAgent });
  }
  await page.send("Page.navigate", { url: `http://127.0.0.1:${port}/?engine=${engine}` });
  const deadline = Date.now() + 20000;
  let report;
  while (Date.now() < deadline) {
    try {
      const evaluated = await page.send("Runtime.evaluate", {
        expression: "window.__report || null",
        returnByValue: true,
      }, 3000);
      if (evaluated.result && evaluated.result.value) {
        report = evaluated.result.value;
        break;
      }
    } catch (error) {
      logs.push(String(error.message || error));
    }
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  await page.send("Target.closeTarget", { targetId }).catch(() => {});
  if (!report) {
    page.close();
    throw new Error(`${engine} page produced no report\n${logs.join("\n") || "(no console)"}`);
  }
  page.close();
  return report;
}

function assertQuiet(label, section) {
  const failures = [];
  if (!section) {
    failures.push(`${label}: missing result`);
    return failures;
  }
  if (section.xss) {
    failures.push(`${label}: event handler ran (${section.xss})`);
  }
  const controllerCalls = (section.fetches || []).filter((url) => url === CONTROLLER_READ);
  if (controllerCalls.length) {
    failures.push(`${label}: handler requested the local controller (${controllerCalls.length})`);
  }
  return failures;
}

function assertCase(report) {
  const failures = [];
  if (report.fatal) {
    return [`${report.engine || "page"} failed to start: ${report.fatal}`];
  }
  if (report.initError) {
    failures.push(`${report.engine}: drawing init failed before paste (${report.initError})`);
  }
  if (!report.dispatched || !report.dispatched.htmlRead || !/onerror/i.test(report.dispatched.htmlRead)) {
    failures.push(`${report.engine}: paste event did not carry the clipboard HTML`);
  }
  if (report.before && report.before.engineBuffer) {
    failures.push(`${report.engine}: engine clipboard was already populated, so this was not a fresh paste`);
  }
  if (report.before && report.before.engineText) {
    failures.push(`${report.engine}: engine text clipboard was already populated, so this was not a fresh paste`);
  }
  failures.push(...assertQuiet(`${report.engine} document paste`, report.afterDocumentPaste));
  if (report.asyncError) {
    failures.push(`${report.engine} async clipboard paste: ${report.asyncError}`);
  }
  failures.push(...assertQuiet(`${report.engine} async clipboard paste`, report.afterAsyncPaste));
  return failures;
}

async function main() {
  const outDir = mkdtempSync(join(tmpdir(), "clipboard-paste-"));
  const bundlePath = join(outDir, "harness.js");
  await esbuild.build({
    absWorkingDir: repoRoot,
    entryPoints: [join(here, "clipboard-html-paste-harness.ts")],
    bundle: true,
    format: "esm",
    platform: "browser",
    outfile: bundlePath,
    plugins: [assetStub],
    define: {
      "import.meta.env.DEV": "false",
      "process.env.NODE_ENV": '"production"',
    },
    banner: {
      js: "const process = { env: { NODE_ENV: 'production' } }; globalThis.process = process;",
    },
    logLevel: "silent",
  });

  const { server, port } = await startServer(bundlePath);
  const profile = mkdtempSync(join(tmpdir(), "clipboard-chrome-"));
  const cdpPort = 9300 + Math.floor(Math.random() * 500);
  process.env.__CDP_PORT = String(cdpPort);
  const chrome = spawn(CHROME, [
    "--headless=new",
    "--disable-gpu",
    "--no-sandbox",
    "--disable-dev-shm-usage",
    `--user-data-dir=${profile}`,
    `--remote-debugging-port=${cdpPort}`,
    "about:blank",
  ], { stdio: "ignore" });

  let browser;
  const failures = [];
  try {
    const browserWs = await waitForCdp(cdpPort);
    browser = connectCdp(browserWs);
    await browser.ready;
    const chromeReport = await runEngine({ browser, port, engine: "react" });
    const vueReport = await runEngine({ browser, port, engine: "vue" });
    const firefoxUserAgent = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";
    const firefoxReport = await runEngine({
      browser,
      port,
      engine: "react",
      userAgent: firefoxUserAgent,
    });
    const firefoxVueReport = await runEngine({
      browser,
      port,
      engine: "vue",
      userAgent: firefoxUserAgent,
    });
    const reports = [
      ["chrome-react", chromeReport],
      ["chrome-vue", vueReport],
      ["firefox-ua-react", firefoxReport],
      ["firefox-ua-vue", firefoxVueReport],
    ];
    for (const [label, report] of reports) {
      const caseFailures = assertCase(report).map((line) => `${label}: ${line}`);
      failures.push(...caseFailures);
      if (caseFailures.length === 0) {
        console.log(`ok ${label}`);
      } else {
        console.log(`FAIL ${label}`);
        console.log(JSON.stringify(report, null, 2));
      }
    }
  } finally {
    if (browser) {
      try { browser.close(); } catch { /* already closed */ }
    }
    chrome.kill();
    server.close();
    await new Promise((resolve) => setTimeout(resolve, 300));
    for (const dir of [outDir, profile]) {
      try {
        rmSync(dir, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
      } catch (error) {
        console.error(`cleanup ${dir}: ${error.message}`);
      }
    }
  }

  if (failures.length) {
    console.error(failures.join("\n"));
    process.exit(1);
  }
  console.log("pasted clipboard HTML did not run");
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
