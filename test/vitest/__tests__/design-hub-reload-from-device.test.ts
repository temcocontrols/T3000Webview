import { beforeEach, describe, expect, it, vi } from "vitest";

/**
 * `reloadUiFromDevice` — the "Reload from device" toolbar button, i.e. "show me what the panel has now".
 *
 * What matters is not the happy path's message but the *target*: the import must be pointed at the
 * project's OWN folder, otherwise `device-import.ts` names a new `…_SN<serial>` sibling and this
 * project is left untouched — which is exactly the "my changes are still there" complaint.
 */

const importProjectFromDevice = vi.fn();

vi.mock("project-editor/build/device-import", () => ({
    importProjectFromDevice: (...args: any[]) => importProjectFromDevice(...args),
}));
vi.mock("project-editor/build/device-rest-client", () => ({
    deviceClient: { connect: vi.fn(), getDeviceInfo: vi.fn(), resetToDefaults: vi.fn() },
}));
vi.mock("project-editor/build/deploy-manifest", () => ({
    invalidateDeployManifest: vi.fn(),
}));
vi.mock("@t3-react/features/design-hub/services/designHubService", () => ({
    designHubService: { recordDeployLog: vi.fn() },
}));

import { parseImportLogStep, reloadUiFromDevice } from "@t3-react/features/design-hub/services/resetService";

const device = {
    serialNumber: 4237,
    deviceName: "MyPanel",
    ip: "192.168.1.50",
    panelId: 4237,
    building: "HQ",
};

/* Deliberately NOT `project/MyPanel_SN4237`: `device-import.ts` builds that name from the device, so a
 * fixture that matched it could not tell "passed the project's own folder" from "passed nothing at all". */
const FILE = "project/HQ-Main/HQ-Main.eez-project";

describe("reloadUiFromDevice (Reload from device)", () => {
    beforeEach(() => {
        importProjectFromDevice.mockReset();
        importProjectFromDevice.mockResolvedValue({
            project: {},
            projectPath: FILE,
            screenCount: 13,
            loadedImageCount: 22,
        });
    });

    it("writes the device's UI into the project's own folder", async () => {
        const result = await reloadUiFromDevice({ device, filePath: FILE });

        expect(importProjectFromDevice).toHaveBeenCalledTimes(1);
        expect(importProjectFromDevice.mock.calls[0][0]).toMatchObject({
            projectDir: "project/HQ-Main",
            device: {
                name: "MyPanel",
                ip: "192.168.1.50",
                serialNumber: 4237,
                panelId: 4237,
            },
        });
        expect(result).toMatchObject({
            success: true,
            screenCount: 13,
            imageCount: 22,
            deviceLabel: "MyPanel (SN 4237)",
        });
    });

    it("accepts a Windows-style project path", async () => {
        await reloadUiFromDevice({
            device,
            filePath: "project\\HQ-Main\\HQ-Main.eez-project",
        });

        expect(importProjectFromDevice.mock.calls[0][0].projectDir).toBe("project/HQ-Main");
    });

    it("never touches the device when it has no address", async () => {
        const result = await reloadUiFromDevice({
            device: { ...device, ip: "" },
            filePath: FILE,
        });

        expect(importProjectFromDevice).not.toHaveBeenCalled();
        expect(result.success).toBe(false);
        expect(result.message).toContain("no IP address");
    });

    it("refuses before a project file exists, rather than importing into a new folder", async () => {
        const result = await reloadUiFromDevice({ device, filePath: undefined });

        expect(importProjectFromDevice).not.toHaveBeenCalled();
        expect(result.success).toBe(false);
        expect(result.message).toContain("Save the project first");
    });

    it("reports a read failure instead of throwing", async () => {
        importProjectFromDevice.mockRejectedValue(new Error("Device unreachable"));

        const result = await reloadUiFromDevice({ device, filePath: FILE });

        expect(result.success).toBe(false);
        expect(result.message).toContain("Device unreachable");
    });

    it("forwards the import's progress lines to the caller", async () => {
        const onLog = vi.fn();
        importProjectFromDevice.mockImplementation(async (opts: any) => {
            opts.onLog?.("✔ Step 0 — Project folder ready");
            return { project: {}, projectPath: FILE, screenCount: 1, loadedImageCount: 0 };
        });

        await reloadUiFromDevice({ device, filePath: FILE, onLog });

        expect(onLog).toHaveBeenCalledWith("✔ Step 0 — Project folder ready");
    });
});

describe("parseImportLogStep", () => {
    it("reads the step number and detail out of a device-import line", () => {
        expect(parseImportLogStep("✔ Step 0 — Project folder ready")).toEqual({
            id: "0",
            detail: "Project folder ready",
        });
        expect(parseImportLogStep("✔ Step 4.5 — Images ready (22 of 22 used by the screens)")).toEqual({
            id: "4.5",
            detail: "Images ready (22 of 22 used by the screens)",
        });
        expect(parseImportLogStep("✔ Step 2 — 15 screens, 22 images, 480x272")).toEqual({
            id: "2",
            detail: "15 screens, 22 images, 480x272",
        });
    });

    it("ignores the pipeline's other lines", () => {
        expect(parseImportLogStep("=> Step 3 — Loading 15 screens...")).toBeUndefined();
        expect(parseImportLogStep("  → screen1: Main — 3KB")).toBeUndefined();
        expect(parseImportLogStep("Importing from MyPanel")).toBeUndefined();
    });
});
