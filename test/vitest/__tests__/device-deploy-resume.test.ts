/**
 * The single-file routes and the transactional deploy, from the client's side.
 *
 * Four behaviours are guarded here, all of them reported from the field:
 *
 *  - N6  a name the device cannot store must be refused before the request, not
 *        answered with a 500 that reads like a device fault.
 *  - N9  a deploy interrupted in transit keeps its staged files, so the next run
 *        continues instead of re-uploading the whole set (38 files, ~2–4 s each).
 *  - N12 an oversized body is refused before it is uploaded, because
 *        `images/push` stores whatever it is given and the picture then never
 *        renders.
 *  - N13 a body that is not base64 is refused the same way: the device answers
 *        200, stores it, and then draws nothing (TC-007 / TC-166).
 */
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { readFileSync } from "node:fs";
import path from "node:path";

import {
    DeviceHttpError,
    DeviceRestClient,
    assertStorableName,
    describeBeginRefusal,
    findUnstagedFiles,
} from "../../../src/lib/eez-studio/project-editor/build/device-rest-client";
import { firmwareToProject } from "../../../src/lib/eez-studio/project-editor/build/firmware-loader";

const png = (bytes: number) => `data:image/png;base64,${"A".repeat(bytes)}`;

/**
 * Two real screens (the firmware's own JSON fixtures) plus two bitmaps. Only two
 * screens keep the fake device's log readable; the idempotence and resume rules
 * do not depend on the count.
 */
function sampleProject(extraBitmaps: any[] = [], rename: (name: string) => string = (n) => n) {
    const dir = path.resolve(process.cwd(), "test/vitest/fixtures/defaultScreens");
    const screens = ["start_up_screen", "time"].map((name) => ({
        name: rename(name),
        json: JSON.parse(readFileSync(path.join(dir, `${name}.json`), "utf8")),
    }));
    const project = firmwareToProject(screens, { panel_name: "Resume fixture", serial_number: 1 });
    project.bitmaps = [
        { name: "background", image: png(2048) },
        { name: "icon", image: png(1024) },
        ...extraBitmaps,
    ] as any;
    return project;
}

interface FakeDevice {
    /** revision the device reports at status/capacity, and what it receives. */
    revision: number;
    files: { path: string; body: string }[];
    /** number of stage requests to accept before the connection drops (Infinity = never). */
    dropAfter: number;
    /** names the device rejects with 413. */
    tooLarge: Set<string>;
    /** paths already staged when `begin` is called. */
    resumeFrom: string[];
    /** capacity fields to override — the defaults have `slot_free === free`. */
    capacity: { free?: number; slot_free?: number; reserved?: number; max_file?: number };
    begins: number;
    staged: string[];
}

const json = (body: any, status = 200) =>
    new Response(JSON.stringify(body), {
        status,
        headers: { "Content-Type": "application/json" },
    });

function install(device: FakeDevice) {
    let stagedCount = 0;
    const fetchMock = vi.fn(async (input: any, init?: any) => {
        const url = String(input);
        const method = (init?.method || "GET").toUpperCase();

        if (url.includes("/api/eez-device/device/status")) {
            return json({ revision: device.revision, slot: "A", revision_note: "" });
        }
        if (url.includes("/api/eez-device/storage/capacity")) {
            return json({
                partition: "screen_data",
                total: 1_920_401,
                used: 0,
                free: device.capacity.free ?? 900_000,
                slot_free: device.capacity.slot_free ?? 900_000,
                reserved: device.capacity.reserved ?? 65536,
                max_file: device.capacity.max_file ?? 256 * 1024,
                active_slot: "A",
                revision: device.revision,
            });
        }
        if (url.includes("/api/eez-device/deploy/begin")) {
            device.begins++;
            return json({
                deploy_id: `d${device.begins}`,
                slot: "B",
                revision: device.revision + 1,
                resume_from: device.resumeFrom,
            });
        }
        if (/\/deploy\/[^/]+\/file\?path=/.test(url)) {
            const path = decodeURIComponent(url.split("path=")[1]);
            if (device.tooLarge.has(path)) {
                return json({ error: "file_too_large" }, 413);
            }
            stagedCount++;
            if (stagedCount > device.dropAfter) {
                // What a timeout or a dropped Wi-Fi link looks like to fetch.
                throw new TypeError("Failed to fetch");
            }
            device.files.push({ path, body: init.body });
            device.staged.push(path);
            return json({ path, staged: true });
        }
        if (/\/deploy\/[^/]+\/commit$/.test(url)) {
            device.revision += 1;
            return json({ ok: true, revision: device.revision, active_slot: "B", applied: false });
        }
        if (/\/deploy\/[^/]+\/abort$/.test(url)) {
            return json({ ok: true });
        }
        if (url.includes("/api/eez-device/images/push")) {
            const body = JSON.parse(init.body);
            if (body.data_base64.length > 256 * 1024) return json({ error: "too big" }, 413);
            return json({ ok: true });
        }
        if (method === "PUT" && url.includes("/api/eez-device/screens/")) {
            return json({ ok: true });
        }
        return json({ error: `unexpected ${method} ${url}` }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);
    return fetchMock;
}

const fakeDevice = (over: Partial<FakeDevice> = {}): FakeDevice => ({
    revision: 2,
    files: [],
    dropAfter: Infinity,
    tooLarge: new Set(),
    resumeFrom: [],
    capacity: {},
    begins: 0,
    staged: [],
    ...over,
});

/** Two bitmaps and two screens — enough to interrupt a deploy half way. */

describe("assertStorableName (N6 / N21)", () => {
    // The limit is the stored path, not the name: the device writes
    // <area>/<name>.json and accepts 56 bytes, refusing 57 with a 500 storage_io.
    it("accepts the longest name that still fits a 56-byte path", () => {
        expect(() => assertStorableName("a".repeat(43), "screen")).not.toThrow(); // 8+43+5 = 56
        expect(() => assertStorableName("a".repeat(44), "image")).not.toThrow(); //  7+44+5 = 56
        expect(() => assertStorableName("ScreenShot_2026-12-13-135509_959")).not.toThrow();
    });

    it("refuses one character more, which the device answers with 500 storage_io", () => {
        expect(() => assertStorableName("a".repeat(44), "screen")).toThrow(/max 43 characters/);
        expect(() => assertStorableName("a".repeat(45), "image")).toThrow(/max 44 characters/);
        expect(() => assertStorableName("has space", "screen")).toThrow(/screen name/);
    });
});

describe("DeviceRestClient.deployTransactional", () => {
    let client: DeviceRestClient;

    beforeEach(() => {
        client = new DeviceRestClient();
        client.connect("192.168.1.66", 1028, 1028);
    });

    afterEach(() => {
        vi.unstubAllGlobals();
    });

    it("stages every file and commits one revision", async () => {
        const device = fakeDevice();
        install(device);
        const commit = await client.deployTransactional(sampleProject(), 3, "home_screen");
        expect(commit.revision).toBe(3);
        expect(device.begins).toBe(1);
        expect(device.staged.length).toBe(4);
        expect(client.getResumeableDeploy()).toBeNull();
    });

    it("keeps the staged files when the connection drops mid-deploy (N9)", async () => {
        const device = fakeDevice({ dropAfter: 2 });
        install(device);
        await expect(client.deployTransactional(sampleProject(), 3, "home_screen")).rejects.toThrow(
            /Deploy again to continue/
        );

        const resume = client.getResumeableDeploy();
        expect(resume).not.toBeNull();
        expect(resume!.staged.length).toBe(2);
        expect(resume!.totalFiles).toBe(4);
        expect(resume!.revision).toBe(3);
    });

    it("continues the interrupted transaction instead of opening a second one", async () => {
        const drop = fakeDevice({ dropAfter: 2 });
        install(drop);
        await expect(client.deployTransactional(sampleProject(), 3, "home_screen")).rejects.toThrow();

        const resumed = fakeDevice();
        install(resumed);
        const commit = await client.deployTransactional(sampleProject(), 3, "home_screen");

        expect(commit.revision).toBe(3);
        // No second `begin`: the same transaction was continued.
        expect(resumed.begins).toBe(0);
        // Only the two files that were still missing went over the wire.
        expect(resumed.staged.length).toBe(2);
        expect(client.getResumeableDeploy()).toBeNull();
    });

    it("starts over when the project changed since the interruption", async () => {
        const drop = fakeDevice({ dropAfter: 2 });
        install(drop);
        await expect(client.deployTransactional(sampleProject(), 3, "home_screen")).rejects.toThrow();

        // One more bitmap: the staged files no longer describe the set.
        const fresh = fakeDevice();
        install(fresh);
        const edited = sampleProject([{ name: "extra", image: png(512) }]);
        const commit = await client.deployTransactional(edited, 3, "home_screen");
        expect(commit.revision).toBe(3);
        expect(fresh.begins).toBe(1);
        expect(fresh.staged.length).toBe(5);
    });

    it("honours a resume_from list the device returns", async () => {
        const device = fakeDevice({ resumeFrom: ["images/background", "images/icon"] });
        install(device);
        await client.deployTransactional(sampleProject(), 3, "home_screen");
        expect(device.staged).toEqual(["screens/start_up_screen", "screens/time"]);
    });

    it("discards the transaction when the device rejects a file", async () => {
        const device = fakeDevice({ tooLarge: new Set(["images/icon"]) });
        install(device);
        const err = await client.deployTransactional(sampleProject(), 3, "home_screen").catch((e) => e);
        expect(err).toBeInstanceOf(DeviceHttpError);
        expect((err as DeviceHttpError).status).toBe(413);
        // A rejected file is a bad set, not a broken wire: nothing is kept.
        expect(client.getResumeableDeploy()).toBeNull();
    });

    it("refuses a screen name too long for a 56-byte stored path, before begin (N21)", async () => {
        /* 44 characters + "screens/" + ".json" = 57 bytes: the device answers
           `500 storage_io` on that file, half-way through the transaction. */
        const device = fakeDevice();
        install(device);
        const tooLong = "a".repeat(44);
        const err = await client
            .deployTransactional(sampleProject([], (n) => (n === "time" ? tooLong : n)), 3, "home_screen")
            .catch((e) => e);
        expect(String(err.message)).toMatch(/cannot be stored on the device/);
        expect(device.begins).toBe(0);
    });

    it("bounds the set by the partition free space, not the slot estimate (N20)", async () => {
        /* SN 1028 reported slot_free 1,649,256 B while the partition itself had
           1,404,596 B free, and a stage then died on a full slot (TC-051). The
           fits-check must use the smaller of the two. */
        const device = fakeDevice({ capacity: { free: 3_000, slot_free: 900_000, reserved: 0 } });
        install(device);
        const err = await client.deployTransactional(sampleProject(), 3, "home_screen").catch((e) => e);
        expect(err).toBeInstanceOf(Error);
        expect(String(err.message)).toMatch(/has 3000 B usable/);
        // Refused before a slot was opened, so nothing has to be cleaned up.
        expect(device.begins).toBe(0);
    });
});

describe("partial set guard (TC-169)", () => {
    // The device activates whatever was staged — a self-consistent slice of the
    // project looks exactly like a small project to it. The studio is the only
    // side that knows the whole set, so it refuses to commit until every file of
    // the export is in the transaction.
    const files = [{ path: "images/icon" }, { path: "screens/a" }, { path: "screens/b" }];

    it("is empty when every file of the set was staged", () => {
        expect(findUnstagedFiles(files, ["images/icon", "screens/a", "screens/b"])).toEqual([]);
    });

    it("names the files that are missing from the transaction", () => {
        expect(findUnstagedFiles(files, ["screens/a"])).toEqual(["images/icon", "screens/b"]);
    });

    it("catches a completely empty transaction", () => {
        expect(findUnstagedFiles(files, [])).toHaveLength(3);
    });
});

describe("schema refusal message (TC-062)", () => {
    // An older firmware answers 422 schema_unsupported before any slot opens.
    it("turns schema_unsupported into an actionable message", () => {
        const msg = describeBeginRefusal(
            422,
            '{"error":"schema_unsupported","supported":[1]}'
        );
        expect(msg).toContain("accepts deploy schema 1 only");
        expect(msg).toContain("update the panel firmware");
    });

    it("keeps the raw answer for anything else", () => {
        expect(describeBeginRefusal(500, "storage_io")).toBe("begin failed: 500 storage_io");
    });
});

describe("DeviceRestClient single-file paths", () => {
    let client: DeviceRestClient;

    beforeEach(() => {
        client = new DeviceRestClient();
        client.connect("192.168.1.66", 1028, 1028);
    });

    afterEach(() => {
        vi.unstubAllGlobals();
    });

    it("refuses a screen name the device cannot store (N6)", async () => {
        install(fakeDevice());
        await expect(
            client.deployScreen("s".repeat(61), { name: "x", json: {} } as any)
        ).rejects.toThrow(/cannot be stored/);
    });

    it("refuses an image body over the reported per-file cap (N12)", async () => {
        const device = fakeDevice();
        install(device);
        await client.getCapacity(); // caches max_file = 256 KB
        const result = await client.pushImages([
            {
                name: "big",
                width: 1,
                height: 1,
                data_base64: "A".repeat(300 * 1024),
                image: png(300 * 1024),
            } as any,
        ]);
        expect(result.deployed).toBe(0);
        expect(result.failures[0].reason).toMatch(/per-file limit/);
    });

    it("refuses an oversized image even before any capacity read (N12)", async () => {
        install(fakeDevice());
        // No getCapacity() first: the guard must fall back to the measured 256 KB.
        const result = await client.pushImages([
            { name: "big", width: 1, height: 1, data_base64: "A".repeat(480 * 1024), image: "x" } as any,
        ]);
        expect(result.deployed).toBe(0);
        expect(result.failures[0].reason).toMatch(/per-file limit/);
        expect(result.failures[0].reason).toMatch(/256 KB/);
    });

    it("refuses an oversized screen even before any capacity read (N12)", async () => {
        install(fakeDevice());
        await expect(
            client.deployScreen("huge", { name: "huge", json: { pad: "x".repeat(300 * 1024) } } as any)
        ).rejects.toThrow(/per-file limit/);
    });

    it("refuses an image body the device could not decode (N13)", async () => {
        install(fakeDevice());
        const result = await client.pushImages([
            { name: "probe", width: 0, height: 0, data_base64: "!!!!", image: "!!!!" } as any,
        ]);
        expect(result.deployed).toBe(0);
        expect(result.failures[0].name).toBe("probe");
        expect(result.failures[0].reason).toMatch(/not valid base64/);
    });

    it("still pushes the valid images of a set that holds one bad payload (N13)", async () => {
        install(fakeDevice());
        const images = client.extractDeviceImages(
            sampleProject([{ name: "corrupt", image: "data:image/png;base64,!!!!" }])
        );
        const result = await client.pushImages(images);
        expect(result.deployed).toBe(2);
        expect(result.failures.map((f) => f.name)).toEqual(["corrupt"]);
    });
});

describe("DeviceRestClient.deployTransactional image payloads (N13)", () => {
    let client: DeviceRestClient;

    beforeEach(() => {
        client = new DeviceRestClient();
        client.connect("192.168.1.66", 1028, 1028);
    });

    afterEach(() => {
        vi.unstubAllGlobals();
    });

    it("refuses an undecodable payload before a slot is opened", async () => {
        const device = fakeDevice();
        const fetchMock = install(device);
        const project = sampleProject([
            { name: "corrupt", image: "data:image/png;base64,!!!!" },
        ]);
        await expect(client.deployTransactional(project, 3, "home_screen")).rejects.toThrow(
            /not valid base64/
        );
        expect(device.begins).toBe(0);
        expect(fetchMock).not.toHaveBeenCalled();
    });
});
