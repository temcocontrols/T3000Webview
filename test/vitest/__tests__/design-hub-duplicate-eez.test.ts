import { afterEach, describe, expect, it, vi } from "vitest";
import { duplicateEezProjectOnDisk } from "@t3-react/features/design-hub/services/projectCatalog";

/**
 * Duplicate of an EEZ/LVGL project = copy the `.eez-project` into a new
 * `project/<name>/<name>.eez-project` folder on disk (TC-149 / N28).
 */

const SOURCE = {
    folder: "Panel",
    name: "Panel",
    file_path: "project/Panel/Panel.eez-project",
    lvgl_version: "9.5.0",
    size: 123,
    modified: 1700000000,
};
const BODY = '{"themesVersion":"v3"}';

function stubApi(existing: string[] = []) {
    const calls: string[] = [];
    const fetchMock = vi.fn(async (url: string, init?: any) => {
        calls.push(`${init?.method ?? "GET"} ${url}`);
        if (url === "/api/eez-studio/projects") {
            return new Response(JSON.stringify({ projects: [SOURCE] }), { status: 200 });
        }
        if (url.startsWith("/api/eez-studio/read-text-file")) {
            return new Response(BODY, { status: 200 });
        }
        if (url.startsWith("/api/eez-studio/file-exists")) {
            const path = decodeURIComponent(url.split("path=")[1]);
            return new Response(JSON.stringify({ exists: existing.includes(path) }), { status: 200 });
        }
        if (url === "/api/eez-studio/make-folder") {
            return new Response(null, { status: 200 });
        }
        if (url.startsWith("/api/eez-studio/write-text-file")) {
            return new Response(null, { status: 200 });
        }
        return new Response(null, { status: 404 });
    });
    vi.stubGlobal("fetch", fetchMock);
    return { calls, fetchMock };
}

afterEach(() => {
    vi.unstubAllGlobals();
});

describe("duplicateEezProjectOnDisk", () => {
    it("copies the .eez-project into a new project/<name>/ folder", async () => {
        const { calls, fetchMock } = stubApi();
        await expect(duplicateEezProjectOnDisk("Panel", "Panel copy")).resolves.toBe("Panel copy");

        const write = fetchMock.mock.calls.find((c: any[]) => String(c[0]).includes("write-text-file"));
        expect(write).toBeTruthy();
        expect(String(write![0])).toContain(
            encodeURIComponent("project/Panel copy/Panel copy.eez-project")
        );
        expect(write![1].body).toBe(BODY);
        expect(calls.some((c) => c.includes("read-text-file") && c.includes(encodeURIComponent(SOURCE.file_path)))).toBe(true);
    });

    it("takes the next free folder name when the copy already exists", async () => {
        stubApi(["project/Panel copy"]);
        await expect(duplicateEezProjectOnDisk("Panel", "Panel copy")).resolves.toBe("Panel copy (2)");
    });

    it("returns null when the source project is not on disk", async () => {
        stubApi();
        await expect(duplicateEezProjectOnDisk("Missing", "X")).resolves.toBeNull();
    });
});
