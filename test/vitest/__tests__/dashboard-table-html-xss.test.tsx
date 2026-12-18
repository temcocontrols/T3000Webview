/**
 * Dashboard table widgets render project-controlled cell values and table
 * configuration through Tabulator. These tests load a dashboard project the
 * same way the editor does and mount the table widget. They fail while a
 * script in that HTML runs in the page, and pass once it does not.
 *
 * The marker handler stands in for a call to the local device API
 * (GET /api/t3_device/users/:serial returns stored device user passwords
 * with no authentication). The test must not contain a secret value.
 */
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import path from "node:path";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import React, { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { runInAction } from "mobx";

import type { IFlowContext } from "project-editor/flow/flow-interfaces";
import type { Widget } from "project-editor/flow/component";

const require = createRequire(import.meta.url);
const bundlePath = path.resolve(
    process.cwd(),
    "test/vitest/.bundle/dashboard-table-xss-entry.js"
);

type EditorBundle = {
    initProjectEditor: (tabs: undefined, tabClass: undefined) => Promise<void>;
    ProjectStore: { create: (context: { type: string }) => ProjectStoreLike };
    loadProject: (store: ProjectStoreLike, project: unknown, makeEditable: boolean) => LoadedProject;
    getProperty: (object: object, name: string) => unknown;
    evalExpression: (context: IFlowContext, widget: Widget, expression: string) => unknown;
    TabulatorExecutionState: new () => { printWidget?: (options: unknown) => void };
    ComponentEnclosure: React.ComponentType<{
        component: Widget;
        flowContext: IFlowContext;
    }>;
};

interface ProjectStoreLike {
    project: LoadedProject;
}

interface LoadedProject {
    userPages: Array<{ components: Widget[] }>;
}

let editor: EditorBundle;

const VISIBLE_CELL = "visible-cell";

let projectStore: ProjectStoreLike;
const mounts: Array<{ root: Root; host: HTMLElement }> = [];

/**
 * happy-dom records the handler attribute and does not run it. Headless Chrome
 * is what the webview uses, and it runs the handler. The marker stands in for
 * a call to the unauthenticated local device API.
 */
function browserRunsHandler(html: string) {
    const out = execFileSync(
        process.execPath,
        [
            path.resolve(process.cwd(), "test/vitest/chrome-html-handlers.mjs"),
            html
        ],
        { encoding: "utf8" }
    ).trim();
    return out === "1";
}

function cellImage(markerCall: string) {
    return `<img src="x" alt="" onerror="${markerCall}">`;
}

function jsonExpr(value: unknown) {
    return "json`" + JSON.stringify(value) + "`";
}

function dashboardProject(widget: Record<string, unknown>) {
    return {
        settings: {
            general: {
                projectType: "dashboard",
                projectVersion: "v3"
            },
            build: {
                configurations: [{ name: "Default" }],
                files: []
            }
        },
        userPages: [
            {
                name: "Main",
                left: 0,
                top: 0,
                width: 800,
                height: 480,
                components: [
                    {
                        type: "TabulatorWidget",
                        left: 0,
                        top: 0,
                        width: 420,
                        height: 280,
                        ...widget
                    }
                ]
            }
        ]
    };
}

function column(
    field: string,
    formatter: string,
    extra: Record<string, unknown> = {}
) {
    return {
        title: field,
        field,
        formatter,
        hozAlign: "left",
        headerHozAlign: "left",
        ...extra
    };
}

function loadWidget(widget: Record<string, unknown>) {
    const project = editor.loadProject(projectStore, dashboardProject(widget), true);
    runInAction(() => {
        projectStore.project = project;
    });
    const page = project.userPages[0];
    const table = page.components[0] as Widget;
    expect(table.type).toBe("TabulatorWidget");
    return table;
}

function editorFlow(): IFlowContext {
    return {
        projectStore,
        flowState: undefined,
        // Front face is the page view: the table widget is shown and the
        // flow-graph overlay (which needs the open document) is not.
        frontFace: true,
        dataContext: {
            has: () => false,
            get: () => undefined
        },
        viewState: {
            transform: {
                clientRect: { left: 0, top: 0, width: 800, height: 600 }
            }
        }
    } as unknown as IFlowContext;
}

async function mountTable(node: React.ReactNode) {
    const host = document.createElement("div");
    host.style.width = "420px";
    host.style.height = "280px";
    document.body.appendChild(host);
    const root = createRoot(host);
    mounts.push({ root, host });
    await act(async () => {
        root.render(node);
    });
    await act(async () => {
        await new Promise(resolve => setTimeout(resolve, 50));
    });
    return host;
}

function renderedHtmlRuns(host: HTMLElement) {
    expect(host.textContent).toContain(VISIBLE_CELL);
    expect(browserRunsHandler(host.innerHTML)).toBe(false);
}

function readPrintHtml(host: HTMLElement) {
    const nodes: Element[] = [host, ...Array.from(host.querySelectorAll("*"))];
    for (const node of nodes) {
        for (const key of Object.keys(node)) {
            if (!key.startsWith("__reactFiber")) {
                continue;
            }
            let fiber = (node as unknown as Record<string, { return?: unknown; stateNode?: { printHtml?: string } }>)[key];
            while (fiber) {
                const state = fiber.stateNode;
                if (state && "printHtml" in state) {
                    try {
                        return state.printHtml;
                    } catch {
                        return undefined;
                    }
                }
                fiber = fiber.return as typeof fiber;
            }
        }
    }
    return undefined;
}

beforeAll(async () => {
    execFileSync(
        process.platform === "win32" ? "npx.cmd" : "npx",
        [
            "vite",
            "build",
            "--config",
            "vitest.config.mjs",
            "--ssr",
            "test/vitest/dashboard-table-xss-entry.ts",
            "--outDir",
            "test/vitest/.bundle",
            "--emptyOutDir"
        ],
        { stdio: "inherit", shell: process.platform === "win32" }
    );
    editor = require(bundlePath) as EditorBundle;
    await editor.initProjectEditor(undefined, undefined);
    projectStore = editor.ProjectStore.create({ type: "project-editor" });

    for (const prop of ["offsetWidth", "offsetHeight", "clientWidth", "clientHeight"] as const) {
        Object.defineProperty(HTMLElement.prototype, prop, {
            configurable: true,
            get() {
                return prop.toLowerCase().includes("width") ? 420 : 280;
            }
        });
    }
}, 120_000);

afterEach(() => {
    for (const mount of mounts.splice(0)) {
        act(() => {
            mount.root.unmount();
        });
        mount.host.remove();
    }
    delete (window as unknown as { __t3TableXss?: unknown }).__t3TableXss;
});

describe("dashboard table HTML is not executed", () => {
    it("does not run a script from an html-formatted cell when the page editor shows the table", async () => {
        const payload = cellImage("window.__t3TableXss()");
        const table = loadWidget({
            data: jsonExpr([
                { note: VISIBLE_CELL, name: payload }
            ]),
            options: {
                layout: "fitColumns",
                headerVisible: true,
                autoColumns: false,
                columns: [
                    column("note", "plaintext"),
                    column("name", "html")
                ]
            }
        });

        const host = await mountTable(table.render(editorFlow(), 420, 280));
        renderedHtmlRuns(host);
    });

    it("does not run a script when advanced column JSON selects the html formatter", async () => {
        const payload = cellImage("window.__t3TableXss()");
        const table = loadWidget({
            data: jsonExpr([{ note: VISIBLE_CELL, name: payload }]),
            options: {
                layout: "fitColumns",
                headerVisible: true,
                autoColumns: false,
                columns: [
                    column("note", "plaintext"),
                    column("name", "plaintext", {
                        advanced: JSON.stringify({ formatter: "html" })
                    })
                ]
            }
        });

        const host = await mountTable(table.render(editorFlow(), 420, 280));
        renderedHtmlRuns(host);
    });

    it("does not run a script when free-form table configuration selects the html formatter and supplies the cells", async () => {
        const payload = cellImage("window.__t3TableXss()");
        const table = loadWidget({
            data: jsonExpr([{ note: "ignored-by-configuration", name: "plain" }]),
            configuration: jsonExpr({
                autoColumns: false,
                data: [{ note: VISIBLE_CELL, name: payload }],
                columns: [
                    column("note", "plaintext"),
                    column("name", "html")
                ]
            }),
            options: {
                layout: "fitColumns",
                headerVisible: true,
                autoColumns: true,
                columns: []
            }
        });

        const host = await mountTable(table.render(editorFlow(), 420, 280));
        renderedHtmlRuns(host);
    });

    it("does not run a script from a configuration footer inserted when the table is shown", async () => {
        const table = loadWidget({
            data: jsonExpr([{ note: VISIBLE_CELL }]),
            configuration: jsonExpr({
                autoColumns: false,
                columns: [column("note", "plaintext")],
                footerElement: cellImage("window.__t3TableXss()")
            }),
            options: {
                layout: "fitColumns",
                headerVisible: true,
                autoColumns: false,
                columns: [column("note", "plaintext")]
            }
        });

        const host = await mountTable(table.render(editorFlow(), 420, 280));
        renderedHtmlRuns(host);
    });

    it("does not run a script from print header or print footer HTML", async () => {
        const table = loadWidget({
            data: jsonExpr([{ note: VISIBLE_CELL }]),
            configuration: jsonExpr({
                autoColumns: false,
                columns: [column("note", "plaintext")],
                printHeader: cellImage("window.__t3TableXss()"),
                printFooter: cellImage("window.__t3TableXss()")
            }),
            options: {
                layout: "fitColumns",
                headerVisible: true,
                autoColumns: false,
                columns: [column("note", "plaintext")]
            }
        });

        const host = await mountTable(table.render(editorFlow(), 420, 280));
        expect(host.textContent).toContain(VISIBLE_CELL);

        const printed = readPrintHtml(host);
        expect(printed).toBeTruthy();
        expect(browserRunsHandler(printed!)).toBe(false);
    });

    it("does not run a script from tick or cross formatter HTML supplied by the project", async () => {
        const table = loadWidget({
            data: jsonExpr([{ note: VISIBLE_CELL, flag: true }]),
            options: {
                layout: "fitColumns",
                headerVisible: true,
                autoColumns: false,
                columns: [
                    column("note", "plaintext"),
                    column("flag", "tickCross", {
                        formatterParams: JSON.stringify({
                            tickElement: cellImage("window.__t3TableXss()")
                        })
                    })
                ]
            }
        });

        const host = await mountTable(table.render(editorFlow(), 420, 280));
        renderedHtmlRuns(host);
    });
});
