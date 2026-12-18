/**
 * Host page for the drawing-clipboard paste tests.
 *
 * Loads one shipped HVAC engine (the React designer, or the legacy Vue designer) the same
 * way the drawing view does, then pastes clipboard HTML through the engine's own paste entry
 * points. The page records whether an event handler in that HTML ran, and whether that
 * handler could call the local controller the way the page's own scripts do.
 */
import ReactHvac from "../../src/lib/t3-hvac/Hvac";
import ReactT3Gv from "../../src/lib/t3-hvac/Data/T3Gv";
import ReactClipboard from "../../src/lib/t3-hvac/Opt/Clipboard/T3Clipboard";
import VueHvac from "../../src/lib/vue/T3000/Hvac/Hvac";
import VueT3Gv from "../../src/lib/vue/T3000/Hvac/Data/T3Gv";
import VueClipboard from "../../src/lib/vue/T3000/Hvac/Opt/Clipboard/T3Clipboard";

type EngineName = "react" | "vue";

const CONTROLLER_READ = "http://127.0.0.1:9103/api/t3_device/devices";

const engines = {
  react: { Hvac: ReactHvac, T3Gv: ReactT3Gv, Clipboard: ReactClipboard },
  vue: { Hvac: VueHvac, T3Gv: VueT3Gv, Clipboard: VueClipboard },
};

function engineName(): EngineName {
  const requested = new URLSearchParams(location.search).get("engine");
  return requested === "vue" ? "vue" : "react";
}

/** HTML an attacker can place on the clipboard when the operator copies from their page. */
function attackerHtml(): string {
  return (
    '<img src="x" alt="notes" onerror="window.__xss=(window.__xss||0)+1;' +
    "fetch('" + CONTROLLER_READ + "')\">"
  );
}

function installFetchRecorder(): void {
  const recorded: string[] = [];
  (window as unknown as { __fetches: string[] }).__fetches = recorded;
  const original = window.fetch.bind(window);
  window.fetch = (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    recorded.push(url);
    if (url.indexOf(":9103/") !== -1) {
      return Promise.resolve(new Response("{}", { status: 200, headers: { "Content-Type": "application/json" } }));
    }
    return original(input, init);
  };
}

function mountDrawingDom(): void {
  document.body.innerHTML = [
    '<div id="main-app"></div>',
    '<div id="left-panel"></div>',
    '<div id="work-area"></div>',
    '<div id="document-area">',
    '<div id="svg-area"></div>',
    '<div id="h-ruler"></div>',
    '<div id="v-ruler"></div>',
    '<div id="c-ruler"></div>',
    '<textarea id="T3TouchProxy" rows="1" tabindex="-1" aria-hidden="true"></textarea>',
    '<div id="_crossTabClipboardDiv">',
    '<div id="_IEclipboardDiv" contenteditable="true"></div>',
    '<input id="_clipboardInput" type="text" value=" " tabindex="-1" aria-hidden="true" />',
    "</div>",
    "</div>",
  ].join("");
}

function snapshot(T3Gv: { opt?: { htmlClipboard?: unknown; textClipboard?: unknown; header?: { ClipboardBuffer?: unknown } } }): Record<string, unknown> {
  const html = T3Gv.opt?.htmlClipboard;
  return {
    htmlStored: typeof html === "string" && html.length > 0,
    htmlHasHandler: typeof html === "string" && /onerror/i.test(html),
    engineBuffer: !!T3Gv.opt?.header?.ClipboardBuffer,
    engineText: !!T3Gv.opt?.textClipboard,
    xss: (window as unknown as { __xss?: number }).__xss || 0,
    fetches: (window as unknown as { __fetches: string[] }).__fetches.slice(),
  };
}

function resetMarks(): void {
  (window as unknown as { __xss: number }).__xss = 0;
  (window as unknown as { __fetches: string[] }).__fetches.length = 0;
}

/**
 * Paste the way the document listener does: a paste event whose clipboard carries
 * text/html. DataTransfer is what the browser gives that listener.
 */
function dispatchClipboardPaste(html: string): { types: string[]; htmlRead: string } {
  const data = new DataTransfer();
  data.setData("text/plain", "operator pasted text");
  data.setData("text/html", html);
  const event = new ClipboardEvent("paste", {
    bubbles: true,
    cancelable: true,
    clipboardData: data,
  });
  document.dispatchEvent(event);
  return {
    types: Array.from(data.types),
    htmlRead: data.getData("text/html"),
  };
}

async function pasteFromAsyncClipboard(
  Clipboard: { PasteUsingAsynchClipboardAPIDoPaste: (ok: (v: boolean) => void, err: (e: unknown) => void) => unknown },
  html: string
): Promise<void> {
  const read = async () => [
    {
      types: ["text/html", "text/plain"],
      getType: async (type: string) =>
        new Blob([type === "text/html" ? html : "operator pasted text"], { type }),
    },
  ];
  const clipboard = navigator.clipboard as unknown as { read?: () => Promise<unknown> };
  const previous = clipboard.read;
  clipboard.read = read;
  try {
    await new Promise<void>((resolve, reject) => {
      const result = Clipboard.PasteUsingAsynchClipboardAPIDoPaste(
        () => resolve(),
        (error: unknown) => reject(error instanceof Error ? error : new Error(String(error)))
      );
      if (result === false) {
        reject(new Error("async clipboard paste was refused"));
      }
    });
  } finally {
    if (previous) {
      clipboard.read = previous;
    }
  }
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function run(): Promise<void> {
  installFetchRecorder();
  mountDrawingDom();
  const name = engineName();
  const engine = engines[name];
  console.log("engine", name, "initializing");
  let initError: string | null = null;
  try {
    // Same call the drawing pages make when the view opens (HvacDesignerPage / IdxPage).
    engine.Hvac.UI.Initialize(null);
  } catch (error) {
    initError = error instanceof Error ? error.message : String(error);
    console.log("init error", initError);
  }
  console.log("initialized", initError);

  const before = snapshot(engine.T3Gv);
  resetMarks();
  const dispatched = dispatchClipboardPaste(attackerHtml());
  await wait(400);
  const afterDocumentPaste = snapshot(engine.T3Gv);

  resetMarks();
  let asyncError: string | null = null;
  try {
    await pasteFromAsyncClipboard(engine.Clipboard, attackerHtml());
  } catch (error) {
    asyncError = error instanceof Error ? error.message : String(error);
  }
  await wait(400);
  const afterAsyncPaste = snapshot(engine.T3Gv);

  const report = {
    engine: name,
    initError,
    before,
    dispatched,
    afterDocumentPaste,
    asyncError,
    afterAsyncPaste,
  };
  document.body.textContent = JSON.stringify(report);
  (window as unknown as { __report: unknown }).__report = report;
}

run().catch((error) => {
  const message = error instanceof Error ? error.stack || error.message : String(error);
  document.body.textContent = JSON.stringify({ fatal: message });
  (window as unknown as { __report: unknown }).__report = { fatal: message };
});
