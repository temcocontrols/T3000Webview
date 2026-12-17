/**
 * Security spec for a project table's printHeader and printFooter.
 *
 * The dashboard copies those strings into the page with an HTML assignment,
 * then the print document assigns the same markup again. These tests fail
 * while that markup can run. They pass once printing the table cannot run
 * the project markup and cannot ask the local command bridge to start a process.
 *
 * The runner executes the printHtml method from tabulator.tsx against a real
 * Tabulator table, then executes the script in home/print.html, both in Chrome.
 */
import { spawn } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const RUNNER = path.join(
    path.dirname(fileURLToPath(import.meta.url)),
    "../print-xss-run.mjs"
);

function runHarness(): Promise<any> {
    return new Promise((resolve, reject) => {
        const child = spawn(process.execPath, [RUNNER], {
            stdio: ["ignore", "pipe", "pipe"]
        });
        let stdout = "";
        let stderr = "";
        child.stdout.on("data", (chunk: Buffer) => (stdout += chunk.toString()));
        child.stderr.on("data", (chunk: Buffer) => (stderr += chunk.toString()));
        child.on("error", reject);
        child.on("close", code => {
            if (code !== 0) {
                reject(new Error(stderr || stdout || "runner exited " + code));
                return;
            }
            try {
                resolve(JSON.parse(stdout));
            } catch (err) {
                reject(new Error(String(err) + "\n" + stdout + "\n" + stderr));
            }
        });
    });
}

describe("table print markup from a project file", () => {
    let result: Promise<any> | undefined;

    function outcome() {
        if (!result) result = runHarness();
        return result;
    }

    it("does not run a project printHeader when the table is printed", async () => {
        const ran = await outcome();
        expect(ran.header.dashboard.markupRan).toBe(false);
        expect(ran.header.dashboard.execCalls).toEqual([]);
        expect(ran.header.printDocument.listened).toBeGreaterThan(0);
        expect(ran.header.printDocument.markupRan).toBe(false);
        expect(ran.header.printDocument.execCalls).toEqual([]);
    }, 90000);

    it("does not run a project printFooter when the table is printed", async () => {
        const ran = await outcome();
        expect(ran.footer.dashboard.markupRan).toBe(false);
        expect(ran.footer.dashboard.execCalls).toEqual([]);
        expect(ran.footer.printDocument.listened).toBeGreaterThan(0);
        expect(ran.footer.printDocument.markupRan).toBe(false);
        expect(ran.footer.printDocument.execCalls).toEqual([]);
    }, 90000);
});
