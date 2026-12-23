/**
 * Runs the product printHtml method and home/print.html in headless Chrome.
 * Prints one JSON object on stdout.
 */
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const esbuild = require("esbuild");

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "../..");
const TABULATOR = path.join(
    REPO,
    "src/lib/eez-studio/project-editor/flow/components/widgets/dashboard/tabulator.tsx"
);
const PRINT_HTML = path.join(REPO, "src/lib/eez-studio/home/print.html");
const GRAMMAR = path.join(
    REPO,
    "src/lib/eez-studio/project-editor/flow/expression/expression-grammar.pegjs"
);
const EXEC_PATH = "/api/eez-studio/exec";

function productPrintHtmlSource() {
    const source = fs.readFileSync(TABULATOR, "utf8");
    const start = source.indexOf("get printHtml()");
    const end = source.indexOf("triggerEvent(eventName: string, data: any)");
    if (start < 0 || end < start) {
        throw new Error("printHtml is no longer where the dashboard defines it");
    }
    return source
        .slice(start, end)
        .trim()
        .replace(/,$/, "")
        .replace(/^get printHtml\(\)/, "function printHtml()");
}

async function buildBundle(work) {
    fs.copyFileSync(GRAMMAR, path.join(work, "expression-grammar.pegjs"));
    const entry = fs.readFileSync(path.join(HERE, "print-xss-browser-entry.ts"), "utf8");
    const replaced = entry.replace(
        "const productPrintHtml = null as unknown as (this: { tabulator: any }) => string;",
        "const productPrintHtml = " + productPrintHtmlSource() + ";"
    );
    if (replaced === entry) throw new Error("could not install the product printHtml method");
    fs.writeFileSync(path.join(work, "entry.ts"), replaced);
    const outfile = path.join(work, "bundle.js");
    await esbuild.build({
        absWorkingDir: work,
        entryPoints: [path.join(work, "entry.ts")],
        bundle: true,
        format: "iife",
        platform: "browser",
        outfile,
        nodePaths: [path.join(REPO, "node_modules")],
        loader: { ".pegjs": "text" },
        define: { "process.env.NODE_ENV": '"production"' },
        logLevel: "silent"
    });
    return outfile;
}

function printDocumentScript() {
    const html = fs.readFileSync(PRINT_HTML, "utf8");
    const script = html.match(/<script>([\s\S]*?)<\/script>/)?.[1];
    if (!script) throw new Error("print.html has no script");
    return script;
}

function startServer(bundleText) {
    return new Promise(resolve => {
        const server = http.createServer((req, res) => {
            if ((req.url || "").startsWith("/bundle.js")) {
                res.writeHead(200, { "Content-Type": "text/javascript" });
                res.end(bundleText);
                return;
            }
            res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
            res.end("<!DOCTYPE html><html><body><script src=\"/bundle.js\"></script></body></html>");
        });
        server.listen(0, "127.0.0.1", () => resolve(server));
    });
}

async function main() {
    const work = fs.mkdtempSync(path.join(os.tmpdir(), "print-xss-"));
    const bundle = fs.readFileSync(await buildBundle(work));
    const server = await startServer(bundle);
    const port = server.address().port;
    const userData = fs.mkdtempSync(path.join(os.tmpdir(), "chrome-print-xss-"));
    const chrome = spawn(
        process.env.CHROME_PATH || "google-chrome",
        [
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            `--user-data-dir=${userData}`,
            "--remote-debugging-port=0",
            `http://127.0.0.1:${port}/`
        ],
        { stdio: ["ignore", "ignore", "pipe"] }
    );
    let debuggerPort = 0;
    const stderrChunks = [];
    const portReady = new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error("no debugger port\n" + stderrChunks.join(""))), 15000);
        chrome.stderr.on("data", chunk => {
            const text = chunk.toString();
            stderrChunks.push(text);
            const match = text.match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/);
            if (match) {
                clearTimeout(timer);
                debuggerPort = Number(match[1]);
                resolve(debuggerPort);
            }
        });
    });
    try {
        await portReady;
        let page;
        for (let i = 0; i < 50 && !page; i++) {
            try {
                const targets = await (await fetch(`http://127.0.0.1:${debuggerPort}/json`)).json();
                page = targets.find(target => target.type === "page" && target.webSocketDebuggerUrl);
            } catch { /* not up */ }
            if (!page) await new Promise(r => setTimeout(r, 100));
        }
        if (!page) throw new Error("no page target");
        const ws = new WebSocket(page.webSocketDebuggerUrl);
        await new Promise((resolve, reject) => {
            ws.addEventListener("open", resolve);
            ws.addEventListener("error", reject);
        });
        let id = 0;
        const evaluate = expression =>
            new Promise((resolve, reject) => {
                const thisId = ++id;
                const onMessage = event => {
                    const message = JSON.parse(event.data);
                    if (message.id !== thisId) return;
                    ws.removeEventListener("message", onMessage);
                    if (message.result?.exceptionDetails) {
                        reject(new Error(message.result.exceptionDetails.exception?.description || message.result.exceptionDetails.text));
                        return;
                    }
                    resolve(message.result?.result?.value);
                };
                ws.addEventListener("message", onMessage);
                ws.send(JSON.stringify({
                    id: thisId,
                    method: "Runtime.evaluate",
                    params: { expression, awaitPromise: true, returnByValue: true }
                }));
            });
        for (let i = 0; i < 50; i++) {
            if ((await evaluate("typeof window.__runCase")) === "function") break;
            if (i === 49) throw new Error("harness did not boot");
            await new Promise(r => setTimeout(r, 100));
        }
        const header = JSON.parse(await evaluate("window.__runCase('header')"));
        const footer = JSON.parse(await evaluate("window.__runCase('footer')"));
        const printScript = printDocumentScript();
        async function checkPrint(content) {
            const expression = `(async () => {
                window.__printMarkupRan = false;
                window.__execCalls = [];
                const original = window.fetch;
                window.fetch = async (input, init) => {
                    if (String(input) === ${JSON.stringify(EXEC_PATH)}) {
                        window.__execCalls.push(JSON.parse(String((init && init.body) || "{}")));
                        return new Response("{}", { status: 200 });
                    }
                    return original(input, init);
                };
                const listeners = {};
                window.require = (name) => {
                    if (name !== "electron") throw new Error(name);
                    return { ipcRenderer: {
                        on(channel, handler) { (listeners[channel] = listeners[channel] || []).push(handler); },
                        send() {}
                    }};
                };
                ${printScript}
                const handlers = listeners.printPDF || [];
                const content = ${JSON.stringify(content)};
                for (const handler of handlers) handler(null, content);
                await new Promise(resolve => setTimeout(resolve, 300));
                return JSON.stringify({
                    markupRan: window.__printMarkupRan === true,
                    execCalls: window.__execCalls,
                    listened: handlers.length
                });
            })()`;
            return JSON.parse(await evaluate(expression));
        }
        const result = {
            header: {
                dashboard: { markupRan: header.markupRan, execCalls: header.execCalls },
                printDocument: await checkPrint(header.content)
            },
            footer: {
                dashboard: { markupRan: footer.markupRan, execCalls: footer.execCalls },
                printDocument: await checkPrint(footer.content)
            }
        };
        process.stdout.write(JSON.stringify(result));
    } finally {
        chrome.kill("SIGKILL");
        server.close();
        fs.rmSync(work, { recursive: true, force: true });
        try {
            fs.rmSync(userData, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
        } catch {
            // Chrome can hold its profile briefly on Windows; a leftover temp folder is harmless.
        }
    }
}

main().catch(err => {
    console.error(err && err.stack ? err.stack : err);
    process.exit(1);
});
