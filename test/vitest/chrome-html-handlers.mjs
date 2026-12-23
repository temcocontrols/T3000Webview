/**
 * Load an HTML fragment in headless Chrome and print 1 when an event-handler
 * attribute runs, 0 otherwise. Chrome is the browser the webview ships in;
 * happy-dom keeps the attribute but does not run it.
 */
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const fragment = process.argv[2] ?? "";
const port = 9222 + (process.pid % 1000);
const profile = mkdtempSync(path.join(tmpdir(), "t3-xss-chrome-"));

const chrome = spawn(
    process.env.CHROME_PATH || "google-chrome",
    [
        "--headless=new",
        "--disable-gpu",
        "--no-sandbox",
        "--disable-dev-shm-usage",
        `--user-data-dir=${profile}`,
        `--remote-debugging-port=${port}`,
        "about:blank"
    ],
    { stdio: "ignore" }
);

let ws;
try {
    let version;
    for (let i = 0; i < 40; i++) {
        try {
            version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
            break;
        } catch {
            await delay(100);
        }
    }
    if (!version) {
        throw new Error("Chrome DevTools did not start");
    }

    const created = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, {
        method: "PUT"
    });
    const target = await created.json();
    if (!target.webSocketDebuggerUrl) {
        const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
        throw new Error(
            "No page websocket: " + JSON.stringify({ status: created.status, target, list })
        );
    }

    ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
        ws.addEventListener("open", resolve);
        ws.addEventListener("error", reject);
    });

    let nextId = 0;
    const pending = new Map();
    ws.addEventListener("message", event => {
        const message = JSON.parse(event.data);
        if (message.id && pending.has(message.id)) {
            const { resolve, reject } = pending.get(message.id);
            pending.delete(message.id);
            if (message.error) {
                reject(new Error(message.error.message));
            } else {
                resolve(message.result);
            }
        }
    });

    function call(method, params = {}) {
        const id = ++nextId;
        return new Promise((resolve, reject) => {
            pending.set(id, { resolve, reject });
            ws.send(JSON.stringify({ id, method, params }));
        });
    }

    const html =
        "<!DOCTYPE html><html><body>" +
        "<script>window.__t3TableXss=function(){document.documentElement.dataset.xss='1'}</script>" +
        fragment +
        "</body></html>";

    await call("Runtime.enable");
    await call("Runtime.evaluate", {
        expression: `document.open(); document.write(${JSON.stringify(html)}); document.close(); true`,
        returnByValue: true
    });
    await delay(300);
    const result = await call("Runtime.evaluate", {
        expression: "document.documentElement.dataset.xss === '1'",
        returnByValue: true
    });
    process.stdout.write(result.result.value ? "1" : "0");
} finally {
    try {
        ws?.close();
    } catch {
        /* already closed */
    }
    chrome.kill("SIGKILL");
}
