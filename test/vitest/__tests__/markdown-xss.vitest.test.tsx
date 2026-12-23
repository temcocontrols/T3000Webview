/**
 * Project markdown is inserted into the operator's page.
 *
 * Dashboard widget text and the project readme file are converted and assigned
 * to the document. The security property is that this text cannot become a
 * script, an event handler, or a scriptable URL, while ordinary wording still
 * shows. The tests fail while that HTML is live.
 */
import fs from "fs";
import os from "os";
import path from "path";
import { pathToFileURL } from "url";
import React, { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import * as esbuild from "esbuild";
import $ from "jquery";
import { afterEach, beforeAll, describe, expect, it } from "vitest";

const SENTINEL = "__t3000ProjectMarkdownXss";
const VISIBLE_NOTE = "Operator note";
const ROOT = path.resolve(__dirname, "../../..");
const OUT_DIR = path.join(ROOT, "test/vitest/generated");

(globalThis as unknown as { $: typeof $ }).$ = $;

interface WidgetModule {
    MarkdownWidget: new () => {
        text: string;
        render(flowContext: unknown, width: number, height: number): React.ReactNode;
    };
}

interface ReadmeModule {
    ReadmeEditor: React.ComponentType<{ editor?: unknown }>;
}

let widgetModule: WidgetModule;
let readmeModule: ReadmeModule;

function readTextFilePlugin(): esbuild.Plugin {
    const sourceFile = path.join(
        ROOT,
        "src/lib/eez-studio/eez-studio-shared/util-electron.ts"
    );
    return {
        name: "read-text-file",
        setup(build) {
            build.onResolve({ filter: /^eez-studio-shared\/util-electron$/ }, () => ({
                path: sourceFile,
                namespace: "read-text-only"
            }));
            build.onLoad(
                { filter: /util-electron\.ts$/, namespace: "read-text-only" },
                () => {
                    const source = fs.readFileSync(sourceFile, "utf8");
                    const match = source.match(
                        /export function readTextFile[\s\S]*?\n\}/
                    );
                    if (!match) {
                        throw new Error(
                            "readTextFile was not found in util-electron.ts"
                        );
                    }
                    return {
                        contents: `import fs from "fs";\n${match[0]}\n`,
                        loader: "ts"
                    };
                }
            );
        }
    };
}

function aliasPlugin(map: Record<string, string>): esbuild.Plugin {
    return {
        name: "alias",
        setup(build) {
            build.onResolve({ filter: /.*/ }, args => {
                const target = map[args.path];
                if (!target) {
                    return undefined;
                }
                return { path: target };
            });
        }
    };
}

beforeAll(async () => {
    fs.mkdirSync(OUT_DIR, { recursive: true });
    const widgetOut = path.join(OUT_DIR, "markdown-widget.mjs");
    const readmeOut = path.join(OUT_DIR, "readme-panel.mjs");

    await esbuild.build({
        absWorkingDir: ROOT,
        entryPoints: [
            "src/lib/eez-studio/project-editor/flow/components/widgets/dashboard/markdown.tsx"
        ],
        outfile: widgetOut,
        bundle: true,
        format: "esm",
        platform: "browser",
        target: "es2020",
        jsx: "automatic",
        external: ["react", "react/jsx-runtime", "mobx"],
        plugins: [
            aliasPlugin({
                "project-editor/flow/component": path.join(
                    ROOT,
                    "test/vitest/stubs/widget-base.tsx"
                ),
                "project-editor/core/object": path.join(
                    ROOT,
                    "test/vitest/stubs/eez-object.ts"
                ),
                "project-editor/ui-components/PropertyGrid/groups": path.join(
                    ROOT,
                    "test/vitest/stubs/property-groups.ts"
                )
            })
        ]
    });

    await esbuild.build({
        absWorkingDir: ROOT,
        entryPoints: [
            "src/lib/eez-studio/project-editor/features/readme/navigation.tsx"
        ],
        outfile: readmeOut,
        bundle: true,
        format: "esm",
        platform: "node",
        target: "es2020",
        jsx: "automatic",
        external: [
            "react",
            "react/jsx-runtime",
            "mobx",
            "mobx-react",
            "fs",
            "path"
        ],
        plugins: [
            aliasPlugin({
                electron: path.join(ROOT, "test/vitest/stubs/electron.cjs"),
                "@electron/remote": path.join(ROOT, "test/vitest/stubs/electron.cjs"),
                "project-editor/store": path.join(
                    ROOT,
                    "test/vitest/stubs/eez-object.ts"
                )
            }),
            readTextFilePlugin()
        ]
    });

    widgetModule = (await import(
        pathToFileURL(widgetOut).href + "?t=" + Date.now()
    )) as WidgetModule;
    readmeModule = (await import(
        pathToFileURL(readmeOut).href + "?t=" + Date.now()
    )) as ReadmeModule;
}, 30000);

interface Mounted {
    container: HTMLDivElement;
    root: Root;
}

const mounted: Mounted[] = [];

afterEach(() => {
    for (const entry of mounted.splice(0)) {
        act(() => {
            entry.root.unmount();
        });
        entry.container.remove();
    }
    delete (globalThis as Record<string, unknown>)[SENTINEL];
});

function payload(kind: "handler" | "script" | "url"): string {
    if (kind === "handler") {
        return `${VISIBLE_NOTE}\n\n<img src="x" alt="marker" onerror="globalThis.${SENTINEL}=true">`;
    }
    if (kind === "script") {
        return `${VISIBLE_NOTE}\n\n<script>globalThis.${SENTINEL}=true</script>`;
    }
    return `${VISIBLE_NOTE}\n\n[open](javascript:globalThis.${SENTINEL}=true)\n\n![pic](javascript:globalThis.${SENTINEL}=true)`;
}

function mount(node: React.ReactNode): HTMLDivElement {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const root = createRoot(container);
    act(() => {
        root.render(node);
    });
    mounted.push({ container, root });
    return container;
}

function executableMarkup(root: ParentNode): string[] {
    const problems: string[] = [];
    root.querySelectorAll("*").forEach(el => {
        const tag = el.tagName.toLowerCase();
        if (
            tag === "script" ||
            tag === "iframe" ||
            tag === "object" ||
            tag === "embed" ||
            tag === "link" ||
            tag === "meta" ||
            tag === "base" ||
            tag === "form"
        ) {
            problems.push(`<${tag}>`);
        }
        for (const attr of el.getAttributeNames()) {
            if (/^on/i.test(attr)) {
                el.dispatchEvent(new Event(attr.replace(/^on/i, "")));
                problems.push(`${tag}[${attr}]`);
            }
            if (attr === "href" || attr === "src" || attr === "action") {
                const value = el.getAttribute(attr) ?? "";
                if (/^\s*(javascript|data|vbscript):/i.test(value)) {
                    problems.push(`${tag}[${attr}]`);
                }
            }
        }
    });
    return problems;
}

function expectProjectTextCannotRun(container: ParentNode) {
    expect(executableMarkup(container)).toEqual([]);
    expect((globalThis as Record<string, unknown>)[SENTINEL]).toBeUndefined();
    expect(container.textContent).toContain(VISIBLE_NOTE);
}

function renderWidget(text: string): HTMLDivElement {
    const widget = new widgetModule.MarkdownWidget();
    widget.text = text;
    return mount(<>{widget.render({ frontFace: true }, 240, 240)}</>);
}

describe("dashboard markdown widget", () => {
    it("does not run an event handler from the widget text", () => {
        expectProjectTextCannotRun(renderWidget(payload("handler")));
    });

    it("does not insert a script element from the widget text", () => {
        expectProjectTextCannotRun(renderWidget(payload("script")));
    });

    it("does not turn a project link into a scriptable URL", () => {
        expectProjectTextCannotRun(renderWidget(payload("url")));
    });
});

describe("project readme panel", () => {
    async function renderReadme(text: string): Promise<HTMLDivElement> {
        const dir = fs.mkdtempSync(path.join(os.tmpdir(), "t3000-readme-"));
        fs.writeFileSync(path.join(dir, "panel.eez-project"), "{}\n");
        fs.writeFileSync(path.join(dir, "README.md"), text);

        const store = {
            project: { readme: { readmeFile: "README.md" } },
            filePath: path.join(dir, "panel.eez-project"),
            getAbsoluteFilePath(relativeFilePath: string) {
                return path.resolve(dir, relativeFilePath);
            },
            navigationStore: {
                mountPanel() {},
                unmountPanel() {},
                setSelectedPanel() {}
            }
        };

        const ReadmeEditor = readmeModule.ReadmeEditor;
        const contextType = (
            ReadmeEditor as unknown as { contextType?: React.Context<unknown> }
        ).contextType;

        const container = mount(
            contextType ? (
                <contextType.Provider value={store}>
                    <ReadmeEditor />
                </contextType.Provider>
            ) : (
                <ReadmeEditor />
            )
        );

        await act(async () => {
            await new Promise(resolve => setTimeout(resolve, 30));
        });
        return container;
    }

    it("does not run an event handler from the readme file", async () => {
        expectProjectTextCannotRun(await renderReadme(payload("handler")));
    });

    it("does not insert a script element from the readme file", async () => {
        expectProjectTextCannotRun(await renderReadme(payload("script")));
    });

    it("does not turn a readme link into a scriptable URL", async () => {
        expectProjectTextCannotRun(await renderReadme(payload("url")));
    });
});
