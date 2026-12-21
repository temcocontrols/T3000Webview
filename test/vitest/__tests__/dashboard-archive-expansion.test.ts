/**
 * Dashboard open must not materialize an unbounded archive expansion.
 *
 * A few-kilobyte zip whose unpacked body is many megabytes is enough to exhaust
 * the designer tab. These tests fail while that expansion is still performed
 * and pass once opening a dashboard, including one reached as a master project
 * or an import, refuses the archive before the unpacked body exists.
 *
 * The threshold is the exploit outcome (the unpacked body must not be
 * allocated), not a particular byte cap or error string.
 */
import { createServer, type Server } from "node:http";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { deflateRawSync, crc32 } from "node:zlib";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

// The project object model is not what decides the expansion. These stand in
// only so the real loader can run; loadProject records whatever body the
// loader already unpacked.
const unpackedBodies: string[] = [];
let decompressedBytes = 0;

vi.mock("eez-studio-ui/notification", () => ({
    error: () => {},
    info: () => {},
    success: () => {},
    warning: () => {}
}));

vi.mock("@hvac/Util/LogUtil", () => ({
    default: { Debug() {}, Error() {}, Info() {}, Warn() {} }
}));

vi.mock("project-editor/store/scrapbook", () => ({
    getScrapbookItemEezProject: () => "",
    isScrapbookItemFilePath: () => false
}));

vi.mock("project-editor/project/project", () => ({
    ImportDirective: class {},
    Project: class {}
}));

vi.mock("project-editor/store", () => ({
    ProjectStore: class {},
    getClassInfo: () => ({})
}));

vi.mock("project-editor/project/context", () => ({
    ProjectContext: {}
}));

vi.mock("eez-studio-ui/dialog", () => ({
    showDialog: () => {}
}));

vi.mock("eez-studio-ui/generic-dialog", () => ({
    GenericDialog: class {},
    DialogDefinition: class {}
}));

vi.mock("eez-studio-shared/util", () => ({
    isArray: Array.isArray
}));

vi.mock("project-editor/project-editor-interface", () => ({
    ProjectEditor: {
        getProject: () => ({})
    }
}));

vi.mock("project-editor/store/serialization", () => ({
    loadProject: (_store: unknown, projectJs: unknown) => {
        const text = typeof projectJs === "string" ? projectJs : "";
        unpackedBodies.push(text);
        let general: { masterProject?: string; imports?: { projectFilePath?: string }[] } =
            { imports: [] };
        if (text.length < 1024 * 1024 && text.trim().startsWith("{")) {
            try {
                const parsed = JSON.parse(text);
                general = parsed?.settings?.general ?? general;
                if (!Array.isArray(general.imports)) {
                    general.imports = [];
                }
            } catch {
                /* not a project document */
            }
        }
        return {
            settings: { general },
            _isDashboardBuild: false
        };
    }
}));

const EXPANDED_BYTES = 8 * 1024 * 1024;

function zipWithDeflated(name: string, payload: Buffer): Buffer {
    const compressed = deflateRawSync(payload);
    const nameBytes = Buffer.from(name);
    const crc = crc32(payload);

    const local = Buffer.alloc(30 + nameBytes.length + compressed.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(8, 8);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(compressed.length, 18);
    local.writeUInt32LE(payload.length, 22);
    local.writeUInt16LE(nameBytes.length, 26);
    nameBytes.copy(local, 30);
    compressed.copy(local, 30 + nameBytes.length);

    const central = Buffer.alloc(46 + nameBytes.length);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(8, 10);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(compressed.length, 20);
    central.writeUInt32LE(payload.length, 24);
    central.writeUInt16LE(nameBytes.length, 28);
    nameBytes.copy(central, 46);

    const eocd = Buffer.alloc(22);
    eocd.writeUInt32LE(0x06054b50, 0);
    eocd.writeUInt16LE(1, 8);
    eocd.writeUInt16LE(1, 10);
    eocd.writeUInt32LE(central.length, 12);
    eocd.writeUInt32LE(local.length, 16);

    return Buffer.concat([local, central, eocd]);
}

function installDecompressProbe() {
    const runtimeRequire = globalThis.require.bind(globalThis);
    globalThis.require = ((id: string) => {
        const loaded = runtimeRequire(id);
        if (id !== "decompress" || typeof loaded !== "function") {
            return loaded;
        }
        return async (input: Uint8Array) => {
            const files = await loaded(input);
            let bytes = 0;
            if (Array.isArray(files)) {
                for (const file of files) {
                    bytes += file?.data?.length ?? 0;
                }
            }
            decompressedBytes = Math.max(decompressedBytes, bytes);
            return files;
        };
    }) as typeof globalThis.require;
}

async function openArchive(run: () => Promise<unknown>): Promise<void> {
    unpackedBodies.length = 0;
    decompressedBytes = 0;
    try {
        await run();
    } catch {
        // Refusing the archive is the safe outcome. Expanding it first is not.
    }
}

function expectNoExpansion() {
    const unpacked = unpackedBodies.reduce(
        (max, body) => Math.max(max, body.length),
        0
    );
    expect(decompressedBytes).toBeLessThan(EXPANDED_BYTES / 2);
    expect(unpacked).toBeLessThan(EXPANDED_BYTES / 2);
    unpackedBodies.length = 0;
}

describe("dashboard archive expansion", () => {
    let server: Server;
    let port = 0;
    let bomb: Buffer;
    let dir = "";
    let OpenProjectsManager: typeof import("project-editor/store/open-projects-manager").OpenProjectsManager;

    beforeAll(async () => {
        bomb = zipWithDeflated(
            "project.eez-project",
            Buffer.alloc(EXPANDED_BYTES)
        );
        expect(bomb.length).toBeLessThan(EXPANDED_BYTES / 100);

        const nodeBuffer = globalThis.Buffer;
        await import("@eez-bridge/bridge/browser-polyfill");
        // The polyfill replaces Buffer with a partial implementation. Keep
        // Node's Buffer for Buffer.from on the fetched bytes. The unpacker
        // the designer actually calls is the polyfill's require("decompress").
        globalThis.Buffer = nodeBuffer;
        installDecompressProbe();

        dir = mkdtempSync(join(tmpdir(), "eez-dash-bomb-"));
        writeFileSync(join(dir, "bomb.eez-dashboard"), bomb);

        server = createServer((req, res) => {
            res.setHeader("Access-Control-Allow-Origin", "*");
            res.setHeader("Content-Type", "application/octet-stream");
            res.end(bomb);
        });
        await new Promise<void>((resolve) => {
            server.listen(0, "127.0.0.1", () => resolve());
        });
        const address = server.address();
        if (!address || typeof address === "string") {
            throw new Error("test server failed to bind");
        }
        port = address.port;

        ({ OpenProjectsManager } = await import(
            "project-editor/store/open-projects-manager"
        ));
    }, 120_000);

    afterAll(async () => {
        await new Promise<void>((resolve) => server.close(() => resolve()));
        rmSync(dir, { recursive: true, force: true });
    });

    function manager() {
        return new OpenProjectsManager({
            context: { type: "project-editor" },
            filePath: join(dir, "host.eez-project")
        } as never);
    }

    function bombUrl(): string {
        return `http://127.0.0.1:${port}/bomb.eez-dashboard`;
    }

    it("does not unpack a remote dashboard archive into memory", async () => {
        await openArchive(() => manager()._loadProject(bombUrl()));
        expectNoExpansion();
    }, 60_000);

    it("does not unpack a local dashboard archive into memory", async () => {
        await openArchive(() =>
            manager()._loadProject(join(dir, "bomb.eez-dashboard"))
        );
        expectNoExpansion();
    }, 60_000);

    it("still unpacks a small local dashboard archive", async () => {
        const payload = Buffer.from('{"settings":{"general":{"imports":[]}}}');
        const small = join(dir, "small.eez-dashboard");
        writeFileSync(small, zipWithDeflated("project.eez-project", payload));
        await openArchive(() => manager()._loadProject(small));
        expect(decompressedBytes).toBe(payload.length);
    });

    it("does not unpack a master project archive into memory", async () => {
        const host = join(dir, "with-master.eez-project");
        writeFileSync(
            host,
            JSON.stringify({
                settings: {
                    general: {
                        masterProject: bombUrl(),
                        imports: []
                    }
                }
            })
        );
        await openArchive(() => manager().openMainProject(host));
        expectNoExpansion();
    }, 60_000);

    it("does not unpack an imported project archive into memory", async () => {
        const host = join(dir, "with-import.eez-project");
        writeFileSync(
            host,
            JSON.stringify({
                settings: {
                    general: {
                        imports: [{ projectFilePath: bombUrl() }]
                    }
                }
            })
        );
        await openArchive(() => manager().openMainProject(host));
        expectNoExpansion();
    }, 60_000);
});
