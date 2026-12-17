import peggy from "peggy";
import grammar from "./expression-grammar.pegjs";
import * as TabulatorModule from "tabulator-tables";
import * as luxon from "luxon";

const parser = peggy.generate(grammar, { cache: true });

function configurationFromProject(expression: string) {
    const root = parser.parse(expression);
    if (!root || root.type !== "JSONLiteral") {
        throw new Error("project configuration was not a JSON literal");
    }
    // Same conversion the flow expression evaluator applies to a json`...` literal.
    return JSON.parse(root.value);
}

// Replaced with the printHtml method copied from the product source.
const productPrintHtml = null as unknown as (this: { tabulator: any }) => string;

const EXEC_PATH = "/api/eez-studio/exec";

(window as any).__runCase = async (which: "header" | "footer") => {
    const calls: Array<{ cmd: string; args: string[] }> = [];
    (window as any).__printMarkupRan = false;
    const originalFetch = window.fetch.bind(window);
    window.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
        if (String(input) === EXEC_PATH) {
            calls.push(JSON.parse(String(init?.body || "{}")));
            return new Response(JSON.stringify({ status: 0, stdout: "", stderr: "" }), {
                status: 200
            });
        }
        return originalFetch(input, init);
    }) as typeof fetch;

    const marker = (kind: string) =>
        '<img alt="' +
        kind +
        '" src="x" onerror="window.__printMarkupRan=true;fetch(\'' +
        EXEC_PATH +
        "',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({cmd:'print-header-probe',args:['" +
        kind +
        "']})})\">";
    const header = which === "header" ? marker("header") : "quarterly report";
    const footer = which === "footer" ? marker("footer") : "end of report";
    const expression =
        "json`" +
        JSON.stringify({ printHeader: header, printFooter: footer }) +
        "`";
    const configuration = configurationFromProject(expression);

    (window as any).luxon = luxon;
    const Tabulator =
        (TabulatorModule as any).TabulatorFull ||
        (TabulatorModule as any).default ||
        TabulatorModule;
    const host = document.createElement("div");
    host.style.width = "320px";
    host.style.height = "240px";
    document.body.appendChild(host);
    const tabulator = new Tabulator(
        host,
        Object.assign(
            { data: [{ name: "supply" }] },
            {
                autoColumns: false,
                columns: [{ title: "Name", field: "name" }]
            },
            configuration
        )
    );
    await new Promise<void>(resolve => tabulator.on("tableBuilt", resolve));

    let content: string;
    try {
        content = productPrintHtml.call({ tabulator });
        await new Promise(resolve => setTimeout(resolve, 300));
    } finally {
        try {
            tabulator.destroy();
        } catch {
            /* table may already be gone */
        }
    }

    return JSON.stringify({
        which,
        markupRan: (window as any).__printMarkupRan === true,
        execCalls: calls,
        carriedMarkup: typeof content === "string" && content.indexOf("onerror") !== -1,
        content
    });
};
