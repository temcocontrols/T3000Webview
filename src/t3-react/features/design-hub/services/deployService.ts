/**
 * deployService.ts — unified "Deploy to Device" pipeline (single source of truth).
 *
 * Used by BOTH the EEZ editor toolbar ("Deploy to Device") and the Design Hub
 * project detail page, so every deploy entry point shares the same logic:
 *   export screens + images → write device-export/ backup → auto-diff against
 *   the last successful deploy-manifest.json → push ONLY the changed screens /
 *   images via direct REST → refresh the manifest → record log + activity →
 *   bind the project to the chosen device.
 *
 * Deploy is incremental and automatic — no manual selection. Every screen and
 * image is hashed and compared with the previous manifest; only the changed
 * PNG(s)/screen(s) are pushed (single-screen PUT / image push). First deploy or
 * "everything changed" falls back to one full deployAllScreens() call. The
 * manifest (which stores the hashes) is only refreshed after a fully
 * successful push so a failed deploy is retried next time.
 *
 * The EEZ/LVGL push is the canonical "deploy to device" for EEZ projects
 * everywhere. Non-EEZ projects (e.g. HVAC) keep their own refresh executor,
 * which hosts pass in via `onDeploy` (see DeployDeviceDrawer).
 */
import { transformToDeviceJson } from "project-editor/build/firmware-export";
import {
    checkDeviceCompatibility,
    formatCompatFindings,
    lvglVersionNewer,
    type CompatReport,
} from "project-editor/build/device-compat";
import { canonicalSignature, contentSignature, MANIFEST_HASH_VERSION } from "project-editor/build/deploy-manifest";
import {
    chooseDeployStrategy,
    commitCountsMismatch,
    isBaselineStale,
} from "project-editor/build/deploy-strategy";
import {
    restoreUntouchedScreens,
    NATIVE_STATE_FILE,
    type NativeState,
} from "project-editor/build/native-state";
import { base64ToBytes, deviceClient, describeOversizedFiles, findOversizedFiles } from "project-editor/build/device-rest-client";
import type { UiModeState } from "project-editor/build/device-rest-client";
import { getDeviceBinding, setDeviceBinding } from "project-editor/build/device-binding";
import { writeTextFile } from "project-editor/build/build";
import { makeFolder } from "eez-studio-shared/util-electron";
import { designHubService } from "./designHubService";
import type { DeployStepInfo, HubProject } from "../types";

/** Re-export so the drawer / callers don't need to import the model file. */
export type { DeployStepInfo } from "../types";
export type { UiMode, UiModeState } from "project-editor/build/device-rest-client";

/** A deployable device (from the device tree API + connectivity fields). */
export interface DeployDevice {
    serialNumber: number;
    name: string;
    detail: string;
    building: string;
    online: boolean;
    /** REST IP (used to push screens). */
    ip?: string;
    /** Panel id (used to push screens). Falls back to panelNumber/serial. */
    panelId?: number;
}

/** Resolved deploy target (the picked device). */
export interface DeployTarget {
    serialNumber: number;
    deviceName?: string;
    ip?: string;
    panelId?: number;
    building?: string;
    floor?: string;
    room?: string;
}

export interface DeployEezOptions {
    /** Hub project record (used for deploy logs + binding + activity). */
    hubProject: HubProject;
    /** In-memory EEZ project object (editor). Omit to load from disk via filePath. */
    project?: any;
    /** EEZ project file path, e.g. project/<folder>/<folder>.eez-project. */
    filePath: string;
    /** Device to deploy to (picked in the drawer, or the currently-bound one). */
    device: DeployTarget;
    /** Live step feed — called as each deploy step completes (progress UI). */
    onStep?: (step: DeployStepInfo) => void;
    /** Persist the in-memory EEZ project to disk before exporting (editor path).
     *  Runs FIRST and is shown as the "save" step in the log. Omit when the
     *  project on disk is already current (e.g. Design Hub). */
    save?: () => Promise<void>;
    /** Per-file limit the device reported (`storage/capacity.max_file`), when the
     *  caller already knows it. Defaults to the measured device constant. */
    maxFileBytes?: number;
}

export interface DeployEezResult {
    success: boolean;
    message: string;
    screens?: string[];
    images?: { name: string; width: number; height: number; color_format?: number | string }[];
    screenCount?: number;
    imageCount?: number;
    manifestPath?: string;
    deployed?: number;
    /** Screen-set revision the device activated (transactional deploys only). */
    revision?: number;
    /** Ordered steps executed during this deploy (for the live UI + log history). */
    steps?: DeployStepInfo[];
    /** What the device cannot render — warnings only when the deploy proceeded. */
    compatibility?: CompatReport;
}

/** Fetch the deployable device list (same source as the Design Hub dialog). */
export async function fetchDeployDevices(): Promise<DeployDevice[]> {
    try {
        const host = window.location.hostname || "localhost";
        const resp = await fetch(`http://${host}:9103/api/t3_device/devices`);
        if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
        const json = await resp.json();
        const raw: any[] = json.devices || [];
        return raw
            .map((d: any) => ({
                serialNumber: d.serialNumber ?? d.SerialNumber ?? d.panel_serial_number ?? 0,
                name: d.nameShowOnTree ?? d.showLabelName ?? d.panel_name ?? "Device",
                detail: [
                    d.buildingName ?? d.Building_Name,
                    d.floorName ?? d.Floor_Name,
                    d.roomName ?? d.Room_Name,
                ]
                    .filter(Boolean)
                    .join(" · "),
                building:
                    d.mainBuildingName ??
                    d.MainBuilding_Name ??
                    d.buildingName ??
                    d.Building_Name ??
                    "Unassigned",
                online: d.isOnline === true || d.isOnline === 1,
                ip: d.ipAddress ?? d.ip ?? undefined,
                panelId: d.panelId ?? d.panel_id ?? d.panelNumber ?? undefined,
            }))
            .filter(
                (d: any) =>
                    Number.isFinite(d.serialNumber) &&
                    d.name &&
                    d.name !== "Unknown" &&
                    d.name !== "(Unknown)"
            );
    } catch {
        return [];
    }
}

/**
 * Read the panel's tri-state UI mode. `auto` means "compiled until a screen set
 * is deployed", which is why a device can report `ui_mode: "compiled"` with a
 * perfectly good deployment sitting in flash.
 */
export async function readPanelUiMode(device: DeployTarget): Promise<UiModeState> {
    if (!device.ip) {
        throw new Error("This device reports no IP address, so the REST API is unreachable.");
    }
    const conn = await deviceClient.connect(
        device.ip,
        device.panelId ?? device.serialNumber,
        device.serialNumber
    );
    if (conn.error) throw new Error(conn.error);
    return deviceClient.getUiMode();
}

async function loadProjectFromDisk(filePath: string): Promise<any> {
    const r = await fetch(
        `/api/eez-studio/read-text-file?path=${encodeURIComponent(filePath)}`
    );
    if (!r.ok) throw new Error(`Cannot read ${filePath}`);
    return JSON.parse(await r.text());
}

/** Read the previous deploy manifest (the last SUCCESSFUL deploy baseline). */
async function readPreviousManifest(manifestPath: string): Promise<any | null> {
    try {
        const r = await fetch(
            `/api/eez-studio/read-text-file?path=${encodeURIComponent(manifestPath)}`
        );
        if (!r.ok) return null;
        const text = await r.text();
        const parsed = text ? JSON.parse(text) : null;
        return parsed && typeof parsed === "object" ? parsed : null;
    } catch {
        return null;
    }
}

/**
 * The snapshot "Load from device" left behind (device-import/native-state.json):
 * the screens exactly as the panel served them. Null when the project was
 * imported before this existed — the deploy then transforms as it always did.
 */
async function readNativeState(baseFolder: string): Promise<NativeState | null> {
    try {
        const r = await fetch(
            `/api/eez-studio/read-text-file?path=${encodeURIComponent(
                baseFolder + "\\device-import\\" + NATIVE_STATE_FILE
            )}`
        );
        if (!r.ok) return null;
        const text = await r.text();
        const parsed = text ? JSON.parse(text) : null;
        return parsed && typeof parsed === "object" ? parsed : null;
    } catch {
        return null;
    }
}

/**
 * Live `device/status` revision, or undefined when it cannot be read (no IP on
 * record, unreachable panel, or firmware without `device/status`). Used to
 * detect a panel whose screens were changed outside this project — see
 * `isBaselineStale`.
 */
async function probeDeviceRevision(
    ip: string,
    panelId: number,
    serialNumber: number
): Promise<number | undefined> {
    if (!ip) return undefined;
    try {
        const conn = await deviceClient.connect(ip, panelId, serialNumber);
        if (conn.error) return undefined;
        return (await deviceClient.getStatus()).revision;
    } catch {
        return undefined;
    }
}

/** Raw native screen JSON that "Load from device" cached in device-import/
 *  (device-import/<screen>.json) — null when absent. This is the actual content
 *  the device had when it was loaded, so it is the authoritative first-deploy
 *  baseline: an unchanged re-export must NOT be pushed back to the device. */
async function readImportStagingScreen(baseFolder: string, name: string): Promise<any | null> {
    try {
        const r = await fetch(
            `/api/eez-studio/read-text-file?path=${encodeURIComponent(baseFolder + "\\device-import\\" + name + ".json")}`
        );
        if (!r.ok) return null;
        const text = await r.text();
        const parsed = text ? JSON.parse(text) : null;
        return parsed && typeof parsed === "object" ? parsed : null;
    } catch {
        return null;
    }
}

/** Content signature of a staging bitmap PNG (device-import/imgs/<name>.png) —
 *  null when absent. Compared against the project bitmap base64 so an unedited
 *  image (data URLs survive the editor round trip byte-for-byte) is skipped. */
async function readImportStagingImageSignature(baseFolder: string, name: string): Promise<string | null> {
    try {
        const r = await fetch(
            `/api/eez-studio/read-file?path=${encodeURIComponent(baseFolder + "\\device-import\\imgs\\" + name + ".png")}`
        );
        if (!r.ok) return null;
        const bytes = new Uint8Array(await r.arrayBuffer());
        let binary = "";
        const CHUNK = 0x8000;
        for (let i = 0; i < bytes.length; i += CHUNK) {
            binary += String.fromCharCode(...bytes.subarray(i, i + CHUNK));
        }
        return contentSignature(btoa(binary));
    } catch {
        return null;
    }
}

/** Names present in a staging folder ([] when it does not exist), suffix stripped. */
async function listStagingNames(folder: string, suffix: string): Promise<string[]> {
    try {
        const r = await fetch(`/api/eez-studio/list-files?path=${encodeURIComponent(folder)}`);
        if (!r.ok) return [];
        const names: unknown = await r.json();
        if (!Array.isArray(names)) return [];
        return names
            .filter((n): n is string => typeof n === "string" && n.toLowerCase().endsWith(suffix))
            .map((n) => n.slice(0, -suffix.length));
    } catch {
        return [];
    }
}

type EmitStep = (
    id: string,
    label: string,
    detail?: string,
    status?: DeployStepInfo["status"],
    error?: string
) => void;

interface TransactionalOutcome {
    deployed: number;
    imagesDeployed: number;
    ok: boolean;
    message: string;
    revision: number;
    slot: string;
}

/**
 * Deploy the whole set as one transaction: stage every image and screen into
 * the inactive slot, then activate it with a single commit record write.
 *
 * The previously active slot keeps serving until that commit succeeds, so a
 * failure at any point (no space, corrupt file, dropped connection) leaves the
 * device on its previous revision instead of a half-written screen set. The
 * new slot starts empty, so screens deleted from the project disappear here
 * too — something the per-file push never did.
 *
 * Returns null when the firmware has no transaction API (older build), letting
 * the caller fall back to per-file pushes.
 */
async function tryTransactionalDeploy(
    project: any,
    startScreen: string,
    counts: { screens: number; images: number },
    emitStep: EmitStep
): Promise<TransactionalOutcome | null> {
    let status;
    try {
        status = await deviceClient.getStatus();
    } catch (e: any) {
        if (/\b404\b/.test(String(e?.message || ""))) {
            return null;
        }
        throw e;
    }

    const revision = (status.revision ?? 0) + 1;
    emitStep(
        "txn-begin",
        "Opened deploy transaction",
        `revision ${revision} · device on slot ${status.slot} at revision ${status.revision}`
    );

    let lastMark = -1;
    const commit = await deviceClient.deployTransactional(project, revision, startScreen, (p) => {
        if (p.phase !== "stage") {
            return;
        }
        const pct = p.total > 0 ? Math.floor((p.done / p.total) * 100) : 100;
        const mark = Math.floor(pct / 25);
        if (mark === lastMark && p.done !== p.total) {
            return;
        }
        lastMark = mark;
        emitStep(
            "txn-stage",
            "Staged files into the inactive slot",
            `${p.done}/${p.total} files · ${p.label}`
        );
    });

    if (commit.ok !== true || commit.revision !== revision) {
        emitStep(
            "txn-commit",
            "Activated the new revision",
            undefined,
            "error",
            commit.error || `device reports revision ${commit.revision}, expected ${revision}`
        );
        return {
            deployed: 0,
            imagesDeployed: 0,
            ok: false,
            message: `Deploy not confirmed by device (revision ${commit.revision})`,
            revision,
            slot: commit.active_slot,
        };
    }

    // TC-169: the device activates whatever was staged and cannot tell a whole
    // project from a slice of one. If its own counts are smaller than the set the
    // studio exported, a partial set is live — say so instead of reporting success.
    const mismatch = commitCountsMismatch(counts, commit);
    if (mismatch) {
        emitStep(
            "txn-commit",
            "Activated a partial set",
            undefined,
            "error",
            `device reports ${mismatch}`
        );
        return {
            deployed: 0,
            imagesDeployed: 0,
            ok: false,
            message:
                `Device activated a partial set (${mismatch}) — deploy the full project again.`,
            revision: commit.revision,
            slot: commit.active_slot,
        };
    }

    emitStep(
        "txn-commit",
        "Activated the new revision",
        `revision ${commit.revision} · slot ${commit.active_slot}`
    );
    // `applied` false means the revision is live in flash but the panel has not
    // reloaded it (the device queues the reload). Not a failed deploy — the next
    // boot picks it up — so surface it as amber rather than red.
    if (commit.applied === false) {
        emitStep(
            "txn-applied",
            "Panel reload pending",
            `revision ${commit.revision} is active in flash but the display did not reload it yet`,
            "skipped"
        );
    }
    return {
        deployed: counts.screens,
        imagesDeployed: counts.images,
        ok: true,
        message:
            `Deployed ${counts.screens} screen${counts.screens === 1 ? "" : "s"} ` +
            `+ ${counts.images} image${counts.images === 1 ? "" : "s"} as revision ${commit.revision} ` +
            `(slot ${commit.active_slot})` +
            (commit.applied === false ? " — panel reload pending" : ""),
        revision: commit.revision,
        slot: commit.active_slot,
    };
}

/**
 * Deploy an EEZ/LVGL project to a device: export → device-export + manifest →
 * push → log → bind. Returns a result the drawer can show inline.
 */
export async function deployEezProject(opts: DeployEezOptions): Promise<DeployEezResult> {
    const { hubProject, device } = opts;

    // ── Step log (what has been done, in order) ──
    const steps: DeployStepInfo[] = [];
    const emitStep = (
        id: string,
        label: string,
        detail?: string,
        status: DeployStepInfo["status"] = "done",
        error?: string
    ) => {
        const info: DeployStepInfo = { id, label, detail, status, error };
        steps.push(info);
        // eslint-disable-next-line no-console
        opts.onStep?.(info);
    };

    // 0. Auto-save the in-memory project to disk FIRST (editor path) so the
    //    export below reads fresh JSON with all unsaved edits included.
    if (opts.save) {
        try {
            await opts.save();
            emitStep("save", "Saved project to disk", "auto-save before export");
        } catch (e: any) {
            emitStep("save", "Saved project to disk", undefined, "error", e?.message || String(e));
            throw new Error(`Auto-save failed before deploy: ${e?.message || e}`);
        }
    }

    // Deploy ALWAYS exports from the saved project FILE on disk.
    // transformToDeviceJson reads raw JSON — feeding it an in-memory EEZ
    // Document (model objects) made every widget except the background panel
    // disappear (tiny/broken device-export files). The EEZ editor Toolbar
    // saves the project before opening the Deploy drawer, so the file is up to
    // date (unsaved edits included).
    let project: any;
    try {
        project = await loadProjectFromDisk(opts.filePath);
    } catch (e) {
        // Last resort: use whatever the caller handed us.
        project = opts.project;
    }
    if (!project) {
        throw new Error(`Cannot load project for deploy: ${opts.filePath}`);
    }
    emitStep(
        "load",
        "Loaded project from disk",
        `${(project?.userPages || []).length} pages, ${(project?.fonts || []).length} fonts, ${(project?.bitmaps || []).length} bitmaps`
    );

    const baseFolder = opts.filePath.replace(/[\\/][^\\/]+$/, "");
    const deviceExportDir = baseFolder + "\\device-export";
    const manifestPath = deviceExportDir + "\\deploy-manifest.json";

    // 1. Generate device JSON + images (front side) from the on-disk project.
    //    Screens untouched since "Load from device" are then replaced by the
    //    JSON the panel served — the export normalizes (and used to rewrite
    //    fonts), so a no-op deploy must reproduce the device exactly, not a
    //    lossy rebuild (see native-state.ts).
    const nativeState = await readNativeState(baseFolder);
    const { screens, restored } = restoreUntouchedScreens(
        transformToDeviceJson(project),
        nativeState
    );
    const screenEntries = Object.entries(screens);
    const screenNames = screenEntries.map(([name]) => name);
    const images = deviceClient.extractDeviceImages(project as any);

    if (restored.length > 0) {
        emitStep(
            "native",
            "Reused the screens the panel already had",
            `${restored.length} unchanged since import — deployed exactly as served`
        );
    }

    emitStep("export", "Exported project to device JSON", `${screenNames.length} screens`);
    if (images.length > 0) {
        emitStep("images", "Extracted device images", `${images.length} images`);
    }

    // 1b. Renderer compatibility check — errors block, warnings do not. An
    //     unsupported widget is not cosmetic: the device draws nothing for it,
    //     so the panel would show a gap that exists nowhere in the editor.
    //
    //     The check also gets the deployment closure: `bitmaps` + `images` are
    //     what the device will actually receive, so a screen that references a
    //     bitmap with no embedded PNG (an import leaves those behind when the
    //     panel did not have the file) is caught here, before anything is
    //     staged, instead of appearing as a blank wallpaper after the commit.
    const compat = checkDeviceCompatibility(screens, {
        bitmaps: project.bitmaps,
        stagedImages: images,
        maxFile: opts.maxFileBytes,
    });
    if (compat.findings.length > 0) {
        const errors = compat.findings.filter((f) => f.level === "error");
        emitStep(
            "compat",
            compat.ok
                ? "Compatibility check passed with warnings"
                : "Compatibility check failed",
            `${compat.errors} error(s), ${compat.warnings} warning(s)`,
            compat.ok ? "done" : "error",
            compat.ok ? undefined : formatCompatFindings(errors)
        );
    }
    if (!compat.ok) {
        // Images and widgets fail differently, so say which kind of problem it is:
        // a broken image leaves a blank area, an unsupported widget draws nothing.
        const imageErrors = compat.findings.filter(
            (f) => f.level === "error" && (f.code === "image-missing" || f.code === "image-too-large")
        ).length;
        return {
            success: false,
            message:
                imageErrors > 0 && imageErrors === compat.errors
                    ? `${compat.errors} image problem(s) would leave the panel blank. Fix them before deploying.`
                    : `${compat.errors} item(s) cannot be rendered by the device. Fix them or remove them before deploying.`,
            screens: screenNames,
            screenCount: screenNames.length,
            imageCount: images.length,
            steps,
            compatibility: compat,
        };
    }

    // Content signatures used to detect what actually changed since the last
    // successful deploy (the deploy-manifest.json baseline). Screens are hashed
    // CANONICALLY (order-insensitive) so an unedited screen exported by
    // firmware-export matches the raw screen JSON the device returned during
    // "Load from device" even when the two use a different key order.
    const screenSignatures: Record<string, string> = {};
    for (const [name, screenData] of screenEntries) {
        screenSignatures[name] = canonicalSignature(screenData);
    }
    const imageSignatures: Record<string, string> = {};
    for (const img of images) {
        imageSignatures[img.name] = contentSignature(img.data_base64);
    }

    // 2. Save device-export/ as a full local backup (all screens + images).
    //    Files are written MINIFIED and UNWRAPPED so they byte-match the
    //    device-native format that device-import/ stores (compact JSON, no
    //    { "<screen>": ... } wrapper). transformToDeviceJson already returns
    //    the native nested schema { bg_color, fonts, bitmaps, widgets }.
    await makeFolder(deviceExportDir);
    const count = screenEntries.length;
    for (const [screenName, screenData] of screenEntries) {
        await writeTextFile(
            deviceExportDir + "\\" + screenName + ".json",
            JSON.stringify(screenData)
        );
    }
    const imageDir = deviceExportDir + "\\images";
    if (images.length > 0) {
        await makeFolder(imageDir);
        for (const img of images) {
            await writeTextFile(
                imageDir + "\\" + img.name + ".json",
                JSON.stringify(img, null, 2)
            );
            await fetch(
                `/api/eez-studio/write-file?path=${encodeURIComponent(imageDir + "\\" + img.name + ".png")}`,
                { method: "POST", body: base64ToBytes(img.data_base64) as unknown as BodyInit }
            );
        }
    }
    emitStep(
        "backup",
        "Wrote device-export/ backup files",
        `${screenNames.length} screen JSONs${images.length > 0 ? ` + ${images.length} image PNGs` : ""}`
    );

    // TC-046: a renamed image or screen leaves its old export file behind. Drop the
    // stale ones so device-export/ matches the set that will be deployed and an old
    // name can never be re-uploaded from the backup. Best effort — the manifest
    // compare already routes a rename (removedImages / removedScreens) to a full,
    // transactional deploy, which is what deletes the old file on the panel.
    try {
        const keptImages = new Set(images.map((img) => img.name));
        for (const suffix of [".png", ".json"]) {
            for (const old of await listStagingNames(imageDir, suffix)) {
                if (keptImages.has(old)) continue;
                await fetch(
                    `/api/eez-studio/delete-file?path=${encodeURIComponent(
                        imageDir + "\\" + old + suffix
                    )}`,
                    { method: "DELETE" }
                );
            }
        }
        const keptScreens = new Set(screenNames);
        for (const old of await listStagingNames(deviceExportDir, ".json")) {
            if (keptScreens.has(old) || old === "deploy-manifest") continue;
            await fetch(
                `/api/eez-studio/delete-file?path=${encodeURIComponent(
                    deviceExportDir + "\\" + old + ".json"
                )}`,
                { method: "DELETE" }
            );
        }
    } catch {
        /* export cleanup is best-effort */
    }

    // Diff against the last SUCCESSFUL deploy (manifest baseline). New/edited
    // screens and images are the ONLY things pushed — no manual selection.
    const previous = await readPreviousManifest(manifestPath);
    // Only trust manifests written by the CURRENT hash scheme — an older/seed
    // manifest (lossy pre-editor hashes or the earlier order-sensitive scheme)
    // would report every screen as changed and force a full deploy.
    const manifestUsable = !!previous && previous.hashVersion === MANIFEST_HASH_VERSION;
    const prevScreenHashes: Record<string, string> =
        manifestUsable && previous.screenHashes && typeof previous.screenHashes === "object"
            ? previous.screenHashes
            : {};
    const prevImageHashes: Record<string, string> =
        manifestUsable && previous.imageHashes && typeof previous.imageHashes === "object"
            ? previous.imageHashes
            : {};
    let baselineSource: string | null = manifestUsable ? "manifest" : null;

    // Is the baseline still TRUE? Change detection is local (project vs
    // manifest), so it cannot see a panel whose screens changed through some
    // other route: a factory reset from the device's own page, a firmware
    // re-flash, or another PC deploying the same panel. The panel's revision is
    // the witness — 0 after a reset, +1 per transactional commit, untouched by a
    // per-file PUT. A mismatch means every screen would "look" unchanged while
    // the panel shows something else, so the baseline is discarded and the set
    // is rebuilt. Unknown (no `device/status`, unreachable) keeps the baseline.
    let baselineStale = false;
    if (manifestUsable && typeof previous.revision === "number") {
        const targetIp = device.ip || getDeviceBinding(opts.filePath)?.ip || "";
        const liveRevision = await probeDeviceRevision(
            targetIp,
            device.panelId ?? device.serialNumber,
            device.serialNumber
        );
        if (isBaselineStale(previous.revision, liveRevision)) {
            baselineStale = true;
            baselineSource = null;
            for (const name of Object.keys(prevScreenHashes)) delete prevScreenHashes[name];
            for (const name of Object.keys(prevImageHashes)) delete prevImageHashes[name];
            emitStep(
                "baseline",
                "Panel changed outside this project",
                `revision ${previous.revision} → ${liveRevision} — baseline discarded, rebuilding the full set`
            );
        }
    }

    // Projects imported BEFORE "Load from device" seeded the baseline (step 5.5 of
    // device-import.ts) have no deploy-manifest yet, but the device ALREADY holds
    // exactly the screens that were read back into device-import/. Use that
    // staging as the baseline so an UNCHANGED import deploys nothing instead of an
    // unconditional full re-push. (The raw import file itself can't be the
    // baseline: it is stored in the flat EEZ layout, which firmware-export only
    // serializes fully AFTER the editor has re-saved it into the nested layout.)
    // Skipped when the panel changed: that staging describes the OLD device too.
    if (!manifestUsable && !baselineStale) {
        let foundStaging = false;
        // Build the baseline from the COMPLETE imported inventory, not only the
        // names still in the project: a screen deleted after "Load from device"
        // would otherwise never enter the baseline, so its removal could not be
        // detected and would never be deployed.
        const stagingScreenNames = await listStagingNames(`${baseFolder}\\device-import`, ".json");
        for (const name of stagingScreenNames) {
            if (name === "deploy-manifest" || name === "native-state" || name.startsWith(".")) continue;
            const staging = await readImportStagingScreen(baseFolder, name);
            if (staging) {
                prevScreenHashes[name] = canonicalSignature(staging);
                foundStaging = true;
            }
        }
        // Fall back to the project's own names for layouts the listing missed.
        for (const [name] of screenEntries) {
            if (name in prevScreenHashes) continue;
            const staging = await readImportStagingScreen(baseFolder, name);
            if (staging) {
                prevScreenHashes[name] = canonicalSignature(staging);
                foundStaging = true;
            }
        }
        if (foundStaging) {
            baselineSource = "device-import";
            // Compare the project bitmaps against the PNGs pulled at import
            // (bitmap data URLs survive the editor round trip byte-for-byte).
            const stagingImageNames = await listStagingNames(`${baseFolder}\\device-import\\imgs`, ".png");
            const imageNames = stagingImageNames.length > 0
                ? stagingImageNames
                : images.map((img) => img.name);
            for (const name of imageNames) {
                const sig = await readImportStagingImageSignature(baseFolder, name);
                if (sig) prevImageHashes[name] = sig;
            }
        }
    }

    const changedScreens = screenEntries
        .filter(([name]) => prevScreenHashes[name] !== screenSignatures[name])
        .map(([name]) => name);
    const changedImages = images.filter(
        (img) => prevImageHashes[img.name] !== imageSignatures[img.name]
    );
    // Deleted screens/images leave no trace in the loops above: comparing only the
    // names still present reports "No changes to deploy" and leaves them on the
    // device. Anything the baseline knows about but the project no longer has counts
    // as a change, so the remaining set gets staged and activated.
    const removedScreens = Object.keys(prevScreenHashes).filter(name => !(name in screenSignatures));
    const removedImages = Object.keys(prevImageHashes).filter(name => !(name in imageSignatures));
    const hasChanges =
        changedScreens.length > 0 ||
        changedImages.length > 0 ||
        removedScreens.length > 0 ||
        removedImages.length > 0;
    // No baseline at all (brand-new project, nothing on the device) or every
    // screen changed → push everything.
    const needsFullDeploy =
        !baselineSource || changedScreens.length === screenEntries.length;
    const removedSummary =
        removedScreens.length || removedImages.length
            ? `, ${removedScreens.length} screen(s)/${removedImages.length} image(s) removed`
            : "";
    emitStep(
        "diff",
        "Compared with last deploy baseline",
        !baselineSource
            ? "no baseline → full deploy"
            : `${changedScreens.length} screen(s), ${changedImages.length} image(s) changed${removedSummary} vs ${baselineSource}`
    );

    // 3. Bind the project to the chosen device (disk binding + hub binding).
    try {
        setDeviceBinding(opts.filePath, {
            ip: device.ip || "",
            panelId: device.panelId ?? device.serialNumber,
            serialNumber: device.serialNumber,
            panelName: device.deviceName || hubProject.name,
            importedAt: new Date().toISOString(),
            status: "bound",
        });
    } catch {
        /* binding file is best-effort */
    }
    try {
        designHubService.saveProjectBinding(hubProject.id, {
            serialNumber: device.serialNumber,
            building: device.building,
            floor: device.floor,
            room: device.room,
        });
    } catch {
        /* hub binding is best-effort */
    }
    emitStep(
        "bind",
        "Bound project to device",
        `SN ${device.serialNumber}${device.ip ? ` · ${device.ip}` : ""}${device.deviceName ? ` · ${device.deviceName}` : ""}`
    );

    // 4. Push ONLY what changed to the chosen device (direct REST). This runs
    //    automatically on every "Deploy to Device" — no user selection needed.
    let pushOk = false;
    let pushMessage = "";
    let deployed = 0;
    let imagesDeployed = 0;
    let deployedRevision: number | undefined;
    /** Revision the panel reported at verify time — recorded for the next deploy. */
    let observedRevision: number | undefined;
    const deployedScreens: string[] = [];
    /** True when the push went file-by-file, i.e. no commit repainted the panel. */
    let usedIncremental = false;

    if (!hasChanges) {
        // Nothing differs from the last successful deploy.
        pushOk = true;
        pushMessage = "No changes to deploy — device is already up to date";
        emitStep("push", "No changes to push", "device already up to date", "skipped");
    } else {
        try {
            const ip = device.ip || getDeviceBinding(opts.filePath)?.ip || "";
            const conn = await deviceClient.connect(
                ip,
                device.panelId ?? device.serialNumber,
                device.serialNumber
            );
            if (conn.error) throw new Error(conn.error);
            emitStep(
                "connect",
                "Connected to device REST API",
                `${ip} (SN ${device.serialNumber})`
            );

            // TC-062: the protocol only gates `schema`. Read what the panel reports and
            // warn when the project targets an LVGL newer than the renderer — a widget
            // or field the older renderer does not know is accepted and renders wrong.
            try {
                const info = await deviceClient.getDeviceInfo();
                emitStep(
                    "device-info",
                    "Read panel firmware",
                    `${info.firmware_version || "unknown firmware"} · LVGL ${info.lvgl_version || "?"}`
                );
                const target = String(project?.settings?.general?.lvglVersion ?? "").trim();
                if (target && info.lvgl_version && lvglVersionNewer(target, info.lvgl_version)) {
                    emitStep(
                        "renderer-version",
                        `Project targets LVGL ${target}, panel renders LVGL ${info.lvgl_version}`,
                        "Widgets or fields newer than the panel's LVGL version may be ignored",
                        "skipped"
                    );
                }
            } catch {
                /* older firmware without /device/info: nothing to compare */
            }

            // Per-file cap: `images/push` and `screens/<name>` never report the
            // limit — they store a body that fits or answer 413 — so read it once
            // here and check every changed file against the real number before
            // anything is uploaded.
            let maxFile = 0;
            try {
                maxFile = (await deviceClient.getCapacity())?.max_file ?? 0;
            } catch {
                /* firmware without /storage/capacity: the per-file guards stay off */
            }

            // A previous attempt that died in transit left its files in the
            // inactive slot; say so, because this run continues from there rather
            // than uploading the whole set again.
            const resumeable = deviceClient.getResumeableDeploy();
            if (resumeable) {
                emitStep(
                    "txn-resume",
                    "Continuing the interrupted deploy",
                    `${resumeable.staged.length}/${resumeable.totalFiles} files already on the device`,
                    "skipped"
                );
            }

            // Preferred path: push ONLY the files this deploy changed.
            //
            // The transactional API is all-or-nothing by design — `deploy/begin`
            // empties the inactive slot and `commit` validates a complete set — so
            // using it for a one-widget edit uploads every screen and image and
            // rewrites both flash slots. The diff above already knows the exact
            // changed set, so a modification-only deploy goes file by file
            // instead: changed images first (a screen may reference a new one),
            // then changed screens. `chooseDeployStrategy` owns the rule; the
            // transaction is kept for deletions and for a deploy with no baseline.
            const useIncremental =
                chooseDeployStrategy({
                    baselineSource,
                    changedScreens: changedScreens.length,
                    changedImages: changedImages.length,
                    removedScreens: removedScreens.length,
                    removedImages: removedImages.length,
                }) === "incremental";

            let txn: TransactionalOutcome | null = null;
            if (!useIncremental) {
                txn = await tryTransactionalDeploy(
                    project,
                    screenNames[0] || "",
                    { screens: count, images: images.length },
                    emitStep
                );
            }

            if (txn) {
                deployed = txn.deployed;
                imagesDeployed = txn.imagesDeployed;
                deployedRevision = txn.revision;
                pushOk = txn.ok;
                pushMessage = txn.message;
                if (txn.ok) {
                    deployedScreens.push(...screenNames);
                }
            } else if (!useIncremental && needsFullDeploy) {
                // First deploy, or everything changed → one full push
                // (images first, then all screens).
                const result = await deviceClient.deployAllScreens(project);
                deployed = result?.deployed ?? 0;
                imagesDeployed = result?.imagesDeployed ?? 0;
                const status = result?.status ?? "ok";
                pushOk = status === "ok";
                /* A best-effort image push can be refused while the screens still land — say which. */
                const refused = (result?.imageFailures ?? [])
                    .map(f => `"${f.name}" — ${f.reason}`)
                    .join("; ");
                pushMessage =
                    status === "ok"
                        ? `Pushed ${deployed} screen${deployed === 1 ? "" : "s"} + ${imagesDeployed} image${imagesDeployed === 1 ? "" : "s"} to device${refused ? ` — device refused ${refused}` : ""}`
                        : `Pushed ${deployed}/${count} screens (${status})${refused ? ` — device refused ${refused}` : ""}`;
                emitStep(
                    "push-all",
                    "Deployed all screens (full push)",
                    `${deployed}/${count} screens + ${imagesDeployed} images`,
                    pushOk ? "done" : "error",
                    pushOk
                        ? refused
                            ? `device refused ${refused}`
                            : undefined
                        : `device returned ${status}${refused ? ` — ${refused}` : ""}`
                );
            } else {
                // Incremental deploy: only the changed files go over the wire.
                // A deletion cannot be expressed this way (a PUT cannot remove),
                // so those deploys are routed to the transaction above; the guard
                // below keeps that true for firmware without the transaction API.
                if (removedScreens.length > 0 || removedImages.length > 0) {
                    throw new Error(
                        `This device cannot delete assets: ${removedScreens.length} screen(s) and ` +
                            `${removedImages.length} image(s) were removed. Update T3000/firmware ` +
                            `so the transactional deploy is available, then deploy again.`
                    );
                }
                // Incremental: push the changed images first (screens may
                // reference them), then only the changed screens.
                usedIncremental = true;
                if (maxFile > 0) {
                    const oversized = findOversizedFiles(
                        [
                            ...changedImages.map((img) => ({
                                path: `images/${img.name}`,
                                body: JSON.stringify({ name: img.name, data_base64: img.data_base64 }),
                            })),
                            ...changedScreens.map((name) => ({
                                path: `screens/${name}`,
                                body: JSON.stringify({ json: screens[name] }),
                            })),
                        ],
                        maxFile
                    );
                    if (oversized.length > 0) {
                        throw new Error(describeOversizedFiles(oversized, maxFile));
                    }
                }
                if (changedImages.length > 0) {
                    const imgRes = await deviceClient.pushImages(changedImages);
                    imagesDeployed = imgRes.deployed;
                    if (imgRes.failed > 0) {
                        /* Name the file and quote the device's own words — a bare count is not a reason. */
                        const why = imgRes.failures
                            .map(f => `"${f.name}" — ${f.reason}`)
                            .join("; ");
                        throw new Error(
                            `${imgRes.failed} image${imgRes.failed === 1 ? "" : "s"} failed to upload: ${why}`
                        );
                    }
                    emitStep(
                        "push-images",
                        "Pushed changed images",
                        `${imagesDeployed} image${imagesDeployed === 1 ? "" : "s"} uploaded`
                    );
                }
                const failed: string[] = [];
                for (const name of changedScreens) {
                    try {
                        await deviceClient.deployScreen(name, screens[name]);
                        deployed++;
                        deployedScreens.push(name);
                        emitStep(
                            `push-screen:${name}`,
                            `Deployed screen "${name}"`,
                            `${Math.round(JSON.stringify(screens[name]).length / 1024)} KB`
                        );
                    } catch (e: any) {
                        failed.push(name);
                        emitStep(
                            `push-screen:${name}`,
                            `Deploy screen "${name}"`,
                            undefined,
                            "error",
                            e?.message || String(e)
                        );
                    }
                }
                pushOk = failed.length === 0;
                pushMessage = pushOk
                    ? changedScreens.length > 0
                        ? `Deployed ${deployed} changed screen${deployed === 1 ? "" : "s"} + ${imagesDeployed} changed image${imagesDeployed === 1 ? "" : "s"}`
                        : `Updated ${imagesDeployed} changed image${imagesDeployed === 1 ? "" : "s"}`
                    : `Failed ${failed.length}/${changedScreens.length} screens: ${failed.join(", ")}`;
                if (changedScreens.length > 0) {
                    emitStep(
                        "push-screens",
                        "Pushed changed screens",
                        pushOk
                            ? `${deployed}/${changedScreens.length} screens deployed`
                            : `${deployed} of ${changedScreens.length} screens deployed, failed: ${failed.join(", ")}`,
                        pushOk ? "done" : "error"
                    );
                }
            }
        } catch (e: any) {
            pushOk = false;
            pushMessage = `Device push failed: ${e?.message || e}`;
            emitStep("push", "Deploy to device", undefined, "error", e?.message || String(e));
        }
    }

    // 4a. Per-file PUTs only write the file — they do not repaint: the panel
    //     keeps drawing what it built at the last commit, and `revision` stays
    //     where it was. Re-post the CURRENT ui-mode, which sets the renderer's
    //     reload flag and rebuilds from flash (the transaction path gets this
    //     for free from its apply step). Doing it before the status check below
    //     means `build_ok` describes the new screens, not the old ones.
    if (pushOk && usedIncremental) {
        try {
            const current = await deviceClient.getUiMode();
            await deviceClient.setUiMode(current.mode);
            emitStep(
                "reload",
                "Reloaded the panel from flash",
                `ui-mode ${current.mode} re-applied`
            );
        } catch (e: any) {
            emitStep(
                "reload",
                "Panel reload skipped",
                e?.message || "firmware without /ui-mode",
                "skipped"
            );
        }
    }

    // 4b. Ask the panel what it is actually running. A deploy response means
    //     "persisted", not "painted": this turns "the panel doesn't show my
    //     design" into a concrete ui_mode / last_error string.
    if (pushOk) {
        try {
            const st = await deviceClient.getStatus();
            observedRevision = st.revision;
            // Under `auto` the device reports whatever the switch resolved to,
            // so show the switch first: a bare "compiled" after a successful
            // deploy reads like nothing happened.
            const modeLabel = st.mode
                ? st.mode === "auto"
                    ? `auto→${st.ui_mode}`
                    : st.mode
                : st.ui_mode;
            const heap = st.heap
                ? ` · heap ${Math.round(st.heap.internal_free / 1024)} KB` +
                  ` (min ${Math.round(st.heap.internal_min / 1024)} KB)`
                : "";
            const tier = st.tier !== undefined ? ` · tier ${st.tier}` : "";
            const notLive =
                st.mode === "auto" && st.ui_mode === "compiled" && st.revision > 0
                    ? " · deployed set not live"
                    : "";
            const detail =
                `${modeLabel} · ${st.current_screen} · rev ${st.revision} (slot ${st.slot})` +
                tier +
                heap +
                notLive +
                (st.mode_failed ? " · auto fell back to compiled" : "") +
                (st.last_error ? ` · ${st.last_error}` : "");
            emitStep(
                "verify",
                st.build_ok
                    ? "Device reports the design is live"
                    : "Device reports a render error",
                detail,
                st.build_ok ? "done" : "error",
                st.build_ok ? undefined : st.last_error
            );
        } catch {
            // Older firmware has no /device/status — not a deploy failure.
            emitStep(
                "verify",
                "Device status not available",
                "firmware without /device/status",
                "skipped"
            );
        }
    }

    // The deploy manifest doubles as the change-detection baseline, so it is
    // only refreshed once the push fully succeeded — otherwise the next deploy
    // retries the same changes. It is also written after a first deploy that
    // established the baseline from device-import/ (even when nothing changed)
    // so later deploys diff against the manifest instead of re-reading staging.
    if (pushOk && (hasChanges || baselineSource === "device-import")) {
        await writeTextFile(
            manifestPath,
            JSON.stringify(
                {
                    hashVersion: MANIFEST_HASH_VERSION,
                    exportedAt: new Date().toISOString(),
                    serialNumber: device.serialNumber,
                    panelId: device.panelId,
                    screenCount: count,
                    imageCount: images.length,
                    /** Revision the panel reported after the last successful deploy. */
                    revision: observedRevision ?? deployedRevision,
                    screens: screenNames,
                    images: images.map((i) => ({
                        name: i.name,
                        width: i.width,
                        height: i.height,
                        color_format: i.color_format,
                    })),
                    screenHashes: screenSignatures,
                    imageHashes: imageSignatures,
                },
                null,
                2
            )
        );
        emitStep(
            "manifest",
            "Saved deploy manifest (new baseline)",
            `${count} screens + ${images.length} images hashed`
        );
    } else {
        emitStep(
            "manifest",
            "Deploy manifest not updated",
            hasChanges ? "push incomplete — will retry on next deploy" : "no changes this run",
            "skipped"
        );
    }

    // 5. Record deploy log + activity.
    const manifestImages = images.map((i) => ({
        name: i.name,
        width: i.width,
        height: i.height,
        color_format: i.color_format,
    }));
    try {
        designHubService.recordDeployLog(hubProject.id, {
            id: `dep-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
            timestamp: new Date().toISOString(),
            serialNumber: device.serialNumber,
            deviceName: device.deviceName,
            status: pushOk ? "success" : "warning",
            message: pushOk
                ? pushMessage
                : `${pushMessage} — screens saved locally to device-export`,
            screenCount: count,
            imageCount: images.length,
            revision: pushOk ? (observedRevision ?? deployedRevision) : undefined,
            screens: Object.keys(screens),
            images: manifestImages,
            manifestPath,
            steps,
        });
    } catch {
        /* log is best-effort */
    }
    try {
        if (pushOk) {
            designHubService.markDeployed(hubProject.id);
        } else {
            designHubService.recordActivity("deployed", `Deploy failed for "${hubProject.name}"`, {
                detail: `SN ${device.serialNumber} — ${pushMessage}`,
                projectId: hubProject.id,
            });
        }
    } catch {
        /* activity is best-effort */
    }

    // Reflect the final deploy state on the disk binding so the hub card keeps
    // showing "Deployed" (not just "Bound") across reloads.
    if (pushOk) {
        try {
            const prev = getDeviceBinding(opts.filePath);
            setDeviceBinding(opts.filePath, {
                ip: device.ip || prev?.ip || "",
                panelId: device.panelId ?? device.serialNumber,
                serialNumber: device.serialNumber,
                panelName: device.deviceName || hubProject.name,
                importedAt: prev?.importedAt || new Date().toISOString(),
                status: "deployed",
                deployedAt: new Date().toISOString(),
            });
        } catch {
            /* binding is best-effort */
        }
    }

    return {
        success: pushOk,
        message: pushOk
            ? pushMessage
            : `${pushMessage} — screens saved locally to device-export`,
        screens: Object.keys(screens),
        images: manifestImages,
        screenCount: count,
        imageCount: images.length,
        manifestPath,
        deployed,
        revision: deployedRevision,
        steps,
        compatibility: compat,
    };
}
