/**
 * device-rest-client.ts — REST API client for direct device communication.
 *
 * Communicates directly with the ESP32 dynamic-display REST API (the device's
 * BACnet/display API). No T3000 proxy and no BACnet fallback — the browser
 * talks straight to the device at http://<device-ip>/api/eez-device (port 80).
 *
 * ┌──────────┐  REST (direct)    ┌──────────┐
 * │ Browser  │ ────────────────→ │  ESP32   │
 * │ (EEZ)    │ ←──────────────── │  Device  │
 * └──────────┘                   └──────────┘
 *
 * Endpoints: GET/PUT /api/eez-device/screens        (full sync)
 *            GET/PUT /api/eez-device/screens/:name  (single screen)
 *            PATCH /api/eez-device/screens/:name    (delta update)
 *            GET/PUT /api/eez-device/images/*       (bitmaps)
 *            GET     /api/eez-device/device/status  (what the panel runs)
 *            GET|POST /api/eez-device/ui-mode       (auto | json | compiled)
 *            POST    /api/eez-device/ui-screen      (navigate the renderer)
 *            GET|POST /api/eez-device/ui-debug      (layout dump)
 */

import { DEVICE_MAX_FILE_BYTES } from "./device-compat";
import { transformToDeviceJson, type DeviceScreen } from "./firmware-export";
import { firmwareToProject, type FirmwareScreen } from "./firmware-loader";

// ═══════════════════════════════════════════════════════════════════
// Types
// ═══════════════════════════════════════════════════════════════════

/** A single key-path change for delta (PATCH) updates. */
export interface DeltaChange {
    /** Dot-separated path, e.g. "widgets.temp_label.obj_text" */
    path: string;
    /** New value to merge at that path */
    value: unknown;
}

/** Response from PUT /api/v1/screens (deploy all). */
export interface DeployAllResponse {
    deployed: number;
    failed: number;
    errors?: { screen: number; name: string; message: string }[];
    status: "ok" | "partial" | "error";
    /** Number of images pushed ahead of the screens (0 if project has no bitmaps). */
    imagesDeployed?: number;
    /** Number of images that failed to push (0 if none). */
    imagesFailed?: number;
    /** Why each image was refused — the device's message, for the deploy error banner. */
    imageFailures?: ImagePushFailure[];
}

/** Device capacity and free space — `GET /api/eez-device/storage/capacity`. */
export interface DeviceCapacity {
    partition: string;
    total: number;
    used: number;
    free: number;
    /** space the next deploy can use (the inactive slot is wiped when it opens) */
    slot_free: number;
    /** never allocated to a deploy */
    reserved: number;
    /** largest single file accepted */
    max_file: number;
    active_slot: "A" | "B";
    revision: number;
}

/**
 * The tri-state UI switch. `auto` runs the compiled UI until a screen set is
 * deployed, so on a fresh device every deploy lands in flash but the panel keeps
 * painting the built-in design — `ui_mode` alone cannot express that.
 */
export type UiMode = "auto" | "json" | "compiled";

/** `GET /api/eez-device/device/status` — what the panel is actually running. */
export interface DeviceStatus {
    /** `json` = the renderer draws the deployed screens, `compiled` = built-in UI. */
    ui_mode: "json" | "compiled";
    /** The switch as configured (absent on firmware older than the tri-state mode). */
    mode?: UiMode;
    /** `auto` wanted JSON but the deployed set could not be served. */
    mode_failed?: boolean;
    tier: number;
    slot: "A" | "B";
    revision: number;
    current_screen: string;
    build_ok: boolean;
    last_error: string;
    /** set when the compiled UI was forced (ui-mode switch), older firmware only */
    forced_compiled?: boolean;
    /** Internal-DRAM pressure; `internal_min` is the low-water mark since boot. */
    heap?: { free: number; internal_free: number; internal_min: number };
    /** No `reserved` here — that is only reported by /storage/capacity. */
    storage?: { total: number; used: number; free: number };
}

/** `GET|POST /api/eez-device/ui-mode` — the switch, not what it resolved to. */
export interface UiModeState {
    ui_mode: "json" | "compiled";
    mode: UiMode;
    mode_failed: boolean;
    forced_compiled: boolean;
}

/** `POST /api/eez-device/ui-mode` — echoes the mode the device accepted. */
export interface UiModeSetResponse {
    ok: boolean;
    ui_mode: "json" | "compiled";
    mode: UiMode;
}

/** `POST /api/eez-device/ui-screen` — queued navigation request. */
export interface UiScreenGotoResponse {
    ok: boolean;
    /** Design name the renderer was asked to show. */
    navigating: string;
}

/** `GET|POST /api/eez-device/ui-debug` — per-screen layout dump state. */
export interface UiLayoutDumpResponse {
    ok: boolean;
    layout_dump: boolean;
}

/** `POST /api/eez-device/deploy/begin` */
export interface DeployBeginResponse {
    deploy_id: string;
    slot: "A" | "B";
    revision: number;
    resume_from: string[];
}

/** `PUT /api/eez-device/deploy/<id>/file` */
export interface StagedFileResponse {
    path: string;
    bytes: number;
    sha256: string;
    staged: true;
}

/** `POST /api/eez-device/deploy/<id>/commit` */
export interface DeployCommitResponse {
    ok: boolean;
    revision: number;
    slot: "A" | "B";
    active_slot: "A" | "B";
    applied: boolean;
    screens?: number;
    images?: number;
    error?: string;
    problems?: { path: string; reason: string }[];
}

export type DeployPhase = "capacity" | "begin" | "stage" | "commit" | "verify" | "done";
export interface DeployProgress {
    phase: DeployPhase;
    done: number;
    total: number;
    label: string;
}

/**
 * Device image JSON — same shape the device returns on image pull.
 * Generated at the front side from project bitmaps before deploy.
 */
export interface DeviceImageJson {
    name: string;
    width: number;
    height: number;
    color_format: string;
    png_base64: string;
    data_base64: string;
    image: string;
}

/** One image the device refused, with the reason it gave for refusing it. */
export interface ImagePushFailure {
    name: string;
    /** The device's own words (`Failed to read body`), never just the status code. */
    reason: string;
    /** Bytes of base64 the push tried to send — the usual cause of a refusal. */
    bytes: number;
}

/** Response from PUT /api/v1/screens/:name (deploy single). */
export interface DeployScreenResponse {
    name: string;
    status: "ok" | "error";
    error?: string;
}

/** Response from a PATCH delta update. */
export interface PatchResponse {
    applied: number;
    rejected: number;
    errors?: { path: string; message: string }[];
    status: "ok" | "partial" | "error";
}

/** Response from GET /api/v1/screens (load all). */
export interface LoadAllResponse {
    screens: FirmwareScreen[];
    meta?: {
        panel_name?: string;
        serial_number?: number;
        firmware_version?: string;
    };
}

/** Response from GET /api/v1/device/info (summary). */
export interface DeviceInfoResponse {
    panel_name: string;
    serial_number: number;
    screen_size: { width: number; height: number };
    screen_count: number;
    /** Screen names in device load order (normalized — see normalizeInfoScreens). */
    screens: string[];
    image_count: number;
    font_count: number;
    firmware_version: string;
    lvgl_version: string;
    dark_theme: boolean;
    color_format: string;
    /** Bitmap names present on the device (newer firmware). */
    images?: string[];
    /** Font names present on the device (newer firmware). */
    fonts?: string[];
}

/** Response from POST /api/eez-device/reset-defaults (factory reset). */
export interface ResetDefaultsResponse {
    status: "ok" | "error";
    /** Screens the device re-seeded from its own embedded defaults. */
    screens_restored?: number;
    message?: string;
}

/** Connection mode determined at connect time. */
export type ConnectionMode = "rest" | "bacnet";

/** Result of attempting to connect to a device. */
export interface ConnectionResult {
    mode: ConnectionMode;
    deviceIp?: string;
    panelId?: number;
    serialNumber?: number;
    error?: string;
}

// ═══════════════════════════════════════════════════════════════════
// Constants
// ═══════════════════════════════════════════════════════════════════

/**
 * Toggle: true = use the Rust mock at /api/eez-device (same-origin, no hardware),
 *         false = real ESP32 dynamic-display REST API (direct HTTP to the device).
 * NOTE: there is no UI toggle — flip this constant manually for mock testing.
 */
const USE_MOCK = false;

/** Mock device base (served by the Rust backend — mirrors the real device API). */
const MOCK_BASE = "/api/eez-device";

/** Real ESP32 dynamic-display REST API (device port 80, base path /api/eez-device). */
const REST_BASE = "/api/eez-device";
// Reachability probe timeout. Do NOT make this tiny: the probe goes through the
// local proxy → Rust backend → the WiFi ESP32, which measured ~2.8s round trip
// for a healthy device (a 2s cap made it look "unreachable" while Postman, with
// no cap, worked). 10s still fails fast enough for a genuinely dead device.
const REACHABILITY_TIMEOUT_MS = 10000;
const REQUEST_TIMEOUT_MS = 30000;
/** Longer budget for deploy/push ops — the device writes screens/images to
 *  flash, and a FULL deploy of every screen over WiFi can take well over the
 *  30s general timeout (surfaced earlier as a proxy "socket hang up"). */
const DEPLOY_TIMEOUT_MS = 120000;

/**
 * Resolve the REST base URL depending on mock/real mode.
 *
 * In real mode the URL is routed through the local T3000 server proxy
 * (`/api/device-rest/<ip>/...`), which forwards to the device server-side.
 * The device sends no CORS headers, so a direct browser→device fetch is
 * blocked; proxying through our own origin avoids that entirely.
 */
function restUrl(path: string, deviceIp?: string): string {
    if (USE_MOCK) {
        return `${MOCK_BASE}/${path}`;
    }
    return `/api/device-rest/${deviceIp}${REST_BASE}/${path}`;
}

/** Decode a base64 string into raw bytes (browser-safe). */
export function base64ToBytes(b64: string): Uint8Array {
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) {
        bytes[i] = bin.charCodeAt(i);
    }
    return bytes;
}

/**
 * Parse PNG width/height from a base64-encoded PNG by reading the IHDR chunk
 * (mirrors `png_dimensions_from_base64` in the Rust mock).
 */
function pngDimensionsFromBase64(b64: string): { width: number; height: number } {
    try {
        const bytes = base64ToBytes(b64);
        // 8-byte PNG signature + IHDR: len(4) "IHDR"(4) width(4) height(4)
        if (
            bytes.length >= 24 &&
            bytes[0] === 0x89 && bytes[1] === 0x50 &&
            bytes[2] === 0x4e && bytes[3] === 0x47
        ) {
            const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
            return { width: dv.getUint32(16), height: dv.getUint32(20) };
        }
    } catch {
        /* not a valid PNG — caller falls back to 0x0 */
    }
    return { width: 0, height: 0 };
}

// ═══════════════════════════════════════════════════════════════════
// DeviceRestClient
// ═══════════════════════════════════════════════════════════════════

/**
 * Normalize the `screens` field of /device/info. Older firmware reports a plain
 * string[] (the array order IS the sequence); newer firmware reports an OBJECT
 * map whose KEYS carry the sequence explicitly:
 *   { "screen1": "start_up_screen", "screen2": "home_screen", ... }
 * Both become an ordered string[] in device load order. For the map form the
 * numeric suffix is the AUTHORITATIVE order (screen1 → 1 … screen13 → 13),
 * regardless of the JSON key insertion order — so `screen10` always sorts after
 * `screen9` (not after `screen1` as a plain lexicographic sort would). Keys that
 * are not of the screen<N> form are kept after the numbered ones, in their
 * original insertion order (stable sort).
 */
function normalizeInfoScreens(screens: any): string[] {
    if (Array.isArray(screens)) {
        // Legacy firmware: the array order is the device sequence — trust it.
        return screens.filter((s): s is string => typeof s === "string");
    }
    if (screens && typeof screens === "object") {
        const entries = Object.entries(screens).map(([key, value]) => ({
            // The numeric part of "screen<N>" is the sequence index.
            index: /^screen(\d+)$/i.exec(key)?.[1] !== undefined ? Number(/^screen(\d+)$/i.exec(key)![1]) : null,
            value,
        }));
        entries.sort((a, b) => {
            const ia = a.index ?? Number.MAX_SAFE_INTEGER;
            const ib = b.index ?? Number.MAX_SAFE_INTEGER;
            if (ia !== ib) return ia - ib;
            return 0; // stable → keeps insertion order for unnumbered keys
        });
        return entries
            .map((e) => e.value)
            .filter((v): v is string => typeof v === "string");
    }
    return [];
}

/** Coerce an optional JSON array of names into string[]. */
function toStringArray(value: any): string[] | undefined {
    return Array.isArray(value) ? value.filter((s): s is string => typeof s === "string") : undefined;
}

/**
 * The reason behind a non-2xx answer, taken from the body that actually arrived.
 *
 * The panel answers `{"status":"error","message":"Failed to read body"}` (or `{"error":"bad_mode"}`)
 * and the local proxy sends its own 502 text, so the body is read first and kept. Without it a failed
 * deploy could only ever say "Device returned 400", which tells the user nothing about the cause.
 */
async function describeHttpFailure(response: Response, what: string): Promise<string> {
    const text = (await response.text().catch(() => "")).trim();
    let parsed: any = null;
    try {
        parsed = text ? JSON.parse(text) : null;
    } catch {
        parsed = null;
    }
    const reason =
        (typeof parsed?.message === "string" && parsed.message) ||
        (typeof parsed?.error === "string" && parsed.error) ||
        text.slice(0, 300);
    return `${what} failed: ${response.status}${reason ? ` — ${reason}` : ""}`;
}

/** A request that never got an HTTP answer (timeout, unreachable panel, dead proxy). */
function describeFetchFailure(e: any): string {
    const name = String(e?.name || "");
    if (name === "TimeoutError" || name === "AbortError") {
        return "the request timed out";
    }
    const message = e?.message ? String(e.message) : String(e);
    return message || "the request could not be sent";
}

/** `412 KB` — the numbers in these messages are read by whoever has to fix the file. */
function kb(bytes: number): string {
    return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

/**
 * The device stores `<area>/<name>.json` and accepts only `[A-Za-z0-9_-]`. The
 * **path**, not the name, is what has a limit: measured on SN 1028 a stored path
 * of 56 bytes is accepted and 57 answers `500 {"error":"storage_io"}` — a
 * message that reads like a flash fault rather than "rename this file".
 * So the name budget is what is left of 56 after `screens/` or `images/` and
 * `.json`: 43 characters for a screen, 44 for an image. A longer name used to
 * pass this guard (it allowed 60) and then fail on the wire half-way through a
 * deploy (TC-142, N21).
 */
const STORED_PATH_MAX = 56;
const NAME_MAX = {
    screen: STORED_PATH_MAX - "screens/".length - ".json".length,
    image: STORED_PATH_MAX - "images/".length - ".json".length,
} as const;

const storableName = (max: number) => new RegExp(`^[A-Za-z0-9_-]{1,${max}}$`);

/** Reject a name the device cannot store, before the request is sent. */
export function assertStorableName(name: string, hint: "image" | "screen" = "image"): void {
    const max = NAME_MAX[hint];
    if (!storableName(max).test(name)) {
        throw new Error(
            `${hint} name "${name}" cannot be stored on the device (letters, digits, "_" or "-", ` +
                `max ${max} characters — the stored path ${hint}s/<name>.json must stay within ` +
                `${STORED_PATH_MAX} bytes) — rename it and deploy again.`
        );
    }
}

/**
 * Files of the set that are not in the transaction (TC-169).
 *
 * The device cannot tell a partial, self-consistent set from a whole project —
 * it activates whatever was staged — so the studio is the only side that can
 * refuse a partial commit: every file of the export has to be staged first.
 */
export function findUnstagedFiles(
    all: { path: string }[],
    staged: string[]
): string[] {
    const have = new Set(staged);
    return all.filter((f) => !have.has(f.path)).map((f) => f.path);
}

/**
 * Turn a refused `deploy/begin` into a message that says what to do.
 *
 * Measured (TC-062): an older firmware answers 422
 * `{"error":"schema_unsupported","supported":[1]}` — the studio only sends
 * schema 1, so that refusal means the panel firmware is older than the studio.
 */
export function describeBeginRefusal(status: number, body: string): string {
    try {
        const parsed = JSON.parse(body);
        if (parsed?.error === "schema_unsupported") {
            const supported = Array.isArray(parsed.supported) ? parsed.supported.join(", ") : "?";
            return (
                `This panel firmware accepts deploy schema ${supported} only, but the studio ` +
                `deploys schema 1 — update the panel firmware or use the matching studio version.`
            );
        }
    } catch {
        /* not JSON: fall back to the raw answer */
    }
    return `begin failed: ${status} ${body}`.trim();
}

/**
 * An HTTP answer from the device, carrying the status so the deploy path can
 * tell "the device said no" (rejected: fix and retry from scratch) from "the
 * wire broke" (the staged files are still on the device: the transaction can be
 * continued).
 */
export class DeviceHttpError extends Error {
    constructor(
        public readonly status: number,
        message: string
    ) {
        super(message);
        this.name = "DeviceHttpError";
    }
}

/** A transaction that failed in transit and whose staged files are still usable. */
export interface ResumeableDeploy {
    deployId: string;
    revision: number;
    slot: string;
    /** Relative paths (`screens/<name>`, `images/<name>`) the device accepted. */
    staged: string[];
    /** Total files in the set, so the UI can say "34 of 38 already uploaded". */
    totalFiles: number;
    /**
     * Fingerprint of the file set (paths + sizes). Anything edited since the
     * interruption changes it, and a resume would then commit a mix of old and
     * new files — so a mismatch discards the transaction instead.
     */
    fingerprint: string;
}

/** Cheap, stable fingerprint of a file set: path + body length, in order. */
function setFingerprint(files: { path: string; body: string }[]): string {
    let h = 5381;
    for (const f of files) {
        const s = `${f.path}:${f.body.length};`;
        for (let i = 0; i < s.length; i++) h = ((h << 5) + h + s.charCodeAt(i)) | 0;
    }
    return `${files.length}:${h}`;
}

/** A staging body larger than the device's per-file cap. */
export interface OversizedFile {
    /** `images/foo` or `screens/bar`. */
    path: string;
    bytes: number;
}

/**
 * Files the device will refuse: one staged body may not exceed `max_file`
 * (measured at exactly 262,144 B; 263,168 B answers 413 `file_too_large`).
 * An image is staged as `{name, data_base64}`, so base64's 4/3 expansion is
 * what usually pushes a PNG over the line.
 */
export function findOversizedFiles(
    files: { path: string; body: string }[],
    maxFile: number
): OversizedFile[] {
    if (!(maxFile > 0)) return [];
    return files
        .filter((f) => f.body.length > maxFile)
        .map((f) => ({ path: f.path, bytes: f.body.length }));
}

/** An image body the device stores with 200 and then cannot decode. */
export interface InvalidImageBody {
    name: string;
    /** `length` — not a multiple of 4; `chars` — characters base64 cannot hold. */
    reason: "length" | "chars";
}

/** What a base64 payload may contain; the device decodes it only when it paints. */
const BASE64_BODY = /^[A-Za-z0-9+/]*={0,2}$/;

/** Longest slice worth regex-testing; the rest only needs the length check. */
const BASE64_SAMPLE = 4096;

/**
 * Images the device would accept and then draw nothing for (N13): measured on
 * SN 1028, `{"name":"probe","data_base64":"!!!!"}` answers **200** and is
 * stored, because neither `images/push` nor the staging PUT decodes the payload
 * — the renderer does, later, and silently. `checkDeviceCompatibility` reports
 * the same defect before a deploy starts; this is the transport's own check so
 * every caller is covered, not just the ones that run compat first.
 */
export function findInvalidImageBodies(
    images: { name?: unknown; data_base64?: unknown }[]
): InvalidImageBody[] {
    const out: InvalidImageBody[] = [];
    for (const img of images) {
        const name = String(img?.name ?? "").trim();
        const data = typeof img?.data_base64 === "string" ? img.data_base64 : "";
        // An absent payload is a different defect: a bitmap with no image at all (N15).
        if (!name || !data) continue;
        if (data.length % 4 !== 0) out.push({ name, reason: "length" });
        else if (!BASE64_BODY.test(data.slice(0, BASE64_SAMPLE))) out.push({ name, reason: "chars" });
    }
    return out;
}

/** One sentence naming every undecodable image and the fix. */
export function describeInvalidImageBodies(images: InvalidImageBody[]): string {
    const one = images.length === 1;
    const list = images
        .map(
            (i) =>
                `"${i.name}" (${i.reason === "length" ? "length is not a multiple of 4" : "not base64"})`
        )
        .join(", ");
    return (
        `${images.length} image${one ? " is" : "s are"} not valid base64: ${list} — the device ` +
        `would store ${one ? "it" : "them"} and draw nothing. Re-add the PNG to that bitmap, then deploy again.`
    );
}

/** One sentence naming every oversized file, the limit and the fix. */
export function describeOversizedFiles(files: OversizedFile[], maxFile: number): string {
    const one = files.length === 1;
    const list = files
        .map((f) => `${f.path} (${kb(f.bytes)} = ${f.bytes.toLocaleString("en-US")} B)`)
        .join(", ");
    return (
        `${files.length} file${one ? "" : "s"} ${one ? "exceeds" : "exceed"} the device's ` +
        `${kb(maxFile)} per-file limit: ${list}. Re-encode the PNG (palette, 256 colours) or ` +
        `split the screen, then deploy again.`
    );
}

export class DeviceRestClient {
    private mode: ConnectionMode = "rest";
    private deviceIp: string = "";
    private panelId: number = 0;
    private serialNumber: number = 0;

    /** Last `storage/capacity.max_file` the device reported (0 = not known yet). */
    private maxFileBytes: number = 0;

    /**
     * The per-file limit to enforce. Falls back to the measured 256 KB when the device has not
     * reported one yet, so a single write that never read `storage/capacity` is still guarded:
     * a body over the cap comes back as `413 file_too_large`, and past 512 KB as the misleading
     * `400 missing_body` (the HTTP read cap), never as a stored-but-unrenderable asset.
     */
    private get perFileLimit(): number {
        return this.maxFileBytes > 0 ? this.maxFileBytes : DEVICE_MAX_FILE_BYTES;
    }

    /**
     * A transaction whose staging was interrupted in transit. Its files are still
     * in the device's inactive slot (`GET deploy/<id>` reports no file list — N9),
     * so the client remembers what it managed to stage and continues instead of
     * re-uploading the whole set.
     */
    private openDeploy: ResumeableDeploy | null = null;

    /** Panel ID used for device image/screen pull path (set by connect()). */
    get devicePanelId(): number {
        return this.panelId;
    }

    /** Device serial number (set by connect()). */
    get deviceSerialNumber(): number {
        return this.serialNumber;
    }

    // ── Connection & Reachability ─────────────────────────────────

    /**
     * Probe a device IP to determine if the REST API is reachable.
     * Returns the connection mode to use.
     *
     * @param deviceIp  IP address of the ESP32 device
     * @param panelId   Optional panel ID (used in image pull path)
     * @param serialNumber Optional serial number (recorded in deploy manifest)
     */
    async connect(
        deviceIp: string,
        panelId?: number,
        serialNumber?: number
    ): Promise<ConnectionResult> {
        // A different device means a different set of flash slots: a transaction
        // remembered on the previous one cannot be continued here.
        if (this.deviceIp !== deviceIp) {
            this.openDeploy = null;
            this.maxFileBytes = 0;
        }
        this.deviceIp = deviceIp;
        this.panelId = panelId ?? 0;
        this.serialNumber = serialNumber ?? 0;

        // Direct REST is the only transport — no BACnet fallback.
        const reachable = await this.isReachable(deviceIp);
        if (reachable) {
            this.mode = "rest";
            return { mode: "rest", deviceIp };
        }

        // ── BACnet fallback removed — direct REST only ──────────────────────
        // if (this.panelId && this.serialNumber) {
        //     this.mode = "bacnet";
        //     return { mode: "bacnet", panelId: this.panelId, serialNumber: this.serialNumber };
        // }

        return {
            mode: "rest",
            error:
                `Device "${deviceIp}" is unreachable via its REST API ` +
                `(${restUrl("device/info", deviceIp)})`,
        };
    }

    /**
     * Quick probe: is the device's REST API alive?
     * Uses a short timeout so the UI doesn't hang on unreachable devices.
     */
    async isReachable(deviceIp: string): Promise<boolean> {
        if (USE_MOCK) return true; // mock always reachable
        try {
            const controller = new AbortController();
            const timer = setTimeout(() => controller.abort(), REACHABILITY_TIMEOUT_MS);
            // GET the lightweight device-info endpoint via the local proxy. The
            // device returns 405 for HEAD and direct fetches are CORS-blocked,
            // so a proxied GET is the reliable probe.
            const response = await fetch(
                `/api/device-rest/${deviceIp}${REST_BASE}/device/info`,
                { method: "GET", signal: controller.signal }
            );
            clearTimeout(timer);
            return response.ok;
        } catch {
            return false;
        }
    }

    get connectionMode(): ConnectionMode {
        return this.mode;
    }

    // ── Device Info (Summary) ────────────────────────────────────

    /**
     * Get lightweight device metadata before fetching screens.
     * REST path: GET /api/v1/device/info
     */
    async getDeviceInfo(): Promise<DeviceInfoResponse> {
        // Direct REST only — BACnet fallback removed.
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }

        const response = await fetch(
            restUrl("device/info", this.deviceIp),
            { signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS) }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}`);
        }
        const json = (await response.json()) as any;
        return {
            panel_name: json.panel_name ?? "",
            serial_number: json.serial_number ?? 0,
            screen_size: json.screen_size ?? { width: 0, height: 0 },
            screen_count: json.screen_count ?? 0,
            // screens may arrive as a string[] (legacy) or an object map
            // {screen1:name,...} — normalize to an ordered name[].
            screens: normalizeInfoScreens(json.screens),
            image_count: json.image_count ?? 0,
            font_count: json.font_count ?? 0,
            firmware_version: json.firmware_version ?? "",
            lvgl_version: json.lvgl_version ?? "",
            dark_theme: json.dark_theme ?? false,
            color_format: json.color_format ?? "",
            images: toStringArray(json.images),
            fonts: toStringArray(json.fonts),
        };
    }

    // ── Full Sync: Load All ───────────────────────────────────────

    /**
     * Load ALL screens from the device.
     * REST path: GET http://<ip>/api/eez-device/screens
     */
    async loadAllScreens(): Promise<LoadAllResponse> {
        // Direct REST only — BACnet fallback removed.
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }
        return this.restLoadAll();
    }

    private async restLoadAll(): Promise<LoadAllResponse> {
        const response = await fetch(
            restUrl("screens", this.deviceIp),
            { signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS) }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}: ${response.statusText}`);
        }
        return response.json();
    }

    // ── BACnet fallback removed — direct REST only ─────────────────────────
    // private async bacnetLoadAll(): Promise<LoadAllResponse> {
    //     const response = await fetch(
    //         `/api/eez-device/screens/pull/${this.panelId}`,
    //         {
    //             method: "POST",
    //             headers: { "Content-Type": "application/json" },
    //             body: JSON.stringify({ serial_number: this.serialNumber }),
    //             signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    //         }
    //     );
    //     if (!response.ok) {
    //         throw new Error(`T3000 returned ${response.status}`);
    //     }
    //     return response.json();
    // }

    // ── Full Sync: Deploy All ─────────────────────────────────────

    /**
     * Deploy ALL screens AND their images to the device.
     *
     * Step 1 — Generate image JSON at the front side: extract the PNG payload
     *          from each project bitmap (data URL) into the device image format
     *          {name,width,height,color_format,png_base64,data_base64,image}.
     * Step 2 — Push images FIRST (the device must have them before any screen
     *          references them by name).
     *          REST:    POST http://<ip>/api/eez-device/images/push
     * Step 3 — Push screens (existing transform + deploy).
     *
     * @param projectJson  The raw .eez-project JSON (parsed object)
     */
    async deployAllScreens(projectJson: Record<string, unknown>): Promise<DeployAllResponse> {
        // Step 1 — generate images at the front side
        const images = this.extractDeviceImages(projectJson);

        // Step 2 — push images first (best-effort; screen push still proceeds)
        let imagesDeployed = 0;
        let imagesFailed = 0;
        let imageFailures: ImagePushFailure[] = [];
        if (images.length > 0) {
            const imgResult = await this.pushImages(images);
            imagesDeployed = imgResult.deployed;
            imagesFailed = imgResult.failed;
            imageFailures = imgResult.failures;
        }

        // Step 3 — transform + push screens
        const deviceScreens = transformToDeviceJson(projectJson as any);
        const screens = Object.entries(deviceScreens).map(([name, screen]) => ({
            name,
            json: screen,
        }));

        // Direct REST only — BACnet fallback removed.
        const result = await this.restDeployAll(screens);

        return { ...result, imagesDeployed, imagesFailed, imageFailures };
    }

    // ── Transactional deploy (screen deploy lifecycle v2) ──────────────
    //
    // All-or-nothing deployment: capacity preflight, then begin → stage every
    // file → commit. A failure before commit leaves the previous screen set
    // active on the device. Contract:
    // docs/internal/features/eez-studio/device-interface-deployment-via-bacnet-design.md

    /** Free space and slot state, used as the pre-deploy gate. */
    async getCapacity(): Promise<DeviceCapacity> {
        const response = await fetch(restUrl("storage/capacity", this.deviceIp), {
            signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
        });
        if (!response.ok) {
            throw new Error(`Device returned ${response.status} for capacity`);
        }
        const capacity: DeviceCapacity = await response.json();
        // Cached so the single-file paths (`images/push`, `screens/<name>`) can
        // enforce the same per-file cap the transaction enforces — they never
        // report it themselves, they either store the file or answer 413.
        this.maxFileBytes = capacity?.max_file;
        return capacity;
    }

    /** What the device is actually running: slot, revision, build state. */
    async getStatus(): Promise<DeviceStatus> {
        const response = await fetch(restUrl("device/status", this.deviceIp), {
            signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
        });
        if (!response.ok) {
            throw new Error(`Device returned ${response.status} for status`);
        }
        return response.json();
    }

    // ── UI mode and renderer debug controls ───────────────────────────
    //
    // `/ui-mode` is the tri-state switch (auto | json | compiled) and is the only
    // way to tell "the deploy did nothing" from "the panel is deliberately on the
    // compiled UI". `/ui-screen` and `/ui-debug` are diagnostics: they act on the
    // live panel, so nothing here is called from the deploy path.

    /** Read the tri-state switch and what it resolved to. */
    async getUiMode(): Promise<UiModeState> {
        const response = await fetch(restUrl("ui-mode", this.deviceIp), {
            signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        if (!response.ok) {
            throw new Error(`Device returned ${response.status} for ui-mode`);
        }
        return response.json();
    }

    /**
     * Set the tri-state switch. In `auto` the device keeps the compiled UI until
     * a screen set is deployed; `json` forces the renderer, `compiled` forces the
     * built-in design.
     */
    async setUiMode(mode: UiMode): Promise<UiModeSetResponse> {
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }
        const response = await fetch(restUrl("ui-mode", this.deviceIp), {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ mode }),
            signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        return this.readUiResponse<UiModeSetResponse>(response, `ui-mode ${mode}`);
    }

    /** Ask the renderer to show a design screen by name. */
    async gotoScreen(name: string): Promise<UiScreenGotoResponse> {
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }
        const response = await fetch(restUrl("ui-screen", this.deviceIp), {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ name }),
            signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        return this.readUiResponse<UiScreenGotoResponse>(response, `goto ${name}`);
    }

    /** Is the per-screen layout dump writing to the device log? */
    async getLayoutDump(): Promise<UiLayoutDumpResponse> {
        const response = await fetch(restUrl("ui-debug", this.deviceIp), {
            signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        if (!response.ok) {
            throw new Error(`Device returned ${response.status} for ui-debug`);
        }
        return response.json();
    }

    /** Toggle the per-screen layout dump (one log line per built widget). */
    async setLayoutDump(enabled: boolean): Promise<UiLayoutDumpResponse> {
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }
        const response = await fetch(restUrl("ui-debug", this.deviceIp), {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ layout: enabled }),
            signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
        });
        return this.readUiResponse<UiLayoutDumpResponse>(
            response,
            `layout dump ${enabled ? "on" : "off"}`
        );
    }

    /**
     * Reads a UI-control response. The device answers JSON errors such as
     * `{"error":"bad_mode","expect":["auto","json","compiled"]}` and the local
     * proxy answers its own 502 body, so the text is read first to keep
     * whichever message actually arrived.
     */
    private async readUiResponse<T>(response: Response, what: string): Promise<T> {
        const text = await response.text();
        let parsed: any = null;
        try {
            parsed = text ? JSON.parse(text) : null;
        } catch {
            parsed = null;
        }
        if (!response.ok) {
            const detail = parsed?.error
                ? `${parsed.error}${
                      Array.isArray(parsed.expect) ? ` (expect ${parsed.expect.join("|")})` : ""
                  }`
                : text.slice(0, 200);
            throw new Error(
                `${what} failed: ${response.status}${detail ? ` ${detail}` : ""}`.trim()
            );
        }
        return (parsed ?? {}) as T;
    }

    /** Opens a deploy transaction and reserves the inactive slot. */
    async beginDeploy(
        revision: number,
        startScreen: string,
        totals: { files: number; bytes: number }
    ): Promise<DeployBeginResponse> {
        const response = await fetch(restUrl("deploy/begin", this.deviceIp), {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
                schema: 1,
                revision,
                start_screen: startScreen,
                files: totals.files,
                bytes: totals.bytes,
            }),
            signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
        });
        if (!response.ok) {
            const detail = await response.text().catch(() => "");
            throw new DeviceHttpError(
                response.status,
                describeBeginRefusal(response.status, detail)
            );
        }
        return response.json();
    }

    /** Stages one file into the inactive slot. `relPath` is `screens/<name>` or `images/<name>`. */
    async stageFile(
        deployId: string,
        relPath: string,
        body: string
    ): Promise<StagedFileResponse> {
        const query = encodeURIComponent(relPath);
        const response = await fetch(
            restUrl(`deploy/${deployId}/file?path=${query}`, this.deviceIp),
            {
                method: "PUT",
                headers: { "Content-Type": "application/json" },
                body,
                signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
            }
        );
        if (!response.ok) {
            const detail = await response.text().catch(() => "");
            throw new DeviceHttpError(
                response.status,
                `stage ${relPath} failed: ${response.status} ${detail}`.trim()
            );
        }
        return response.json();
    }

    /** Validates the staged set and activates it with one record write. */
    async commitDeploy(deployId: string): Promise<DeployCommitResponse> {
        const response = await fetch(restUrl(`deploy/${deployId}/commit`, this.deviceIp), {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: "{}",
            signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
        });
        const payload = await response.json().catch(() => null);
        if (!response.ok) {
            const problems = payload?.problems
                ?.map((p: { path: string; reason: string }) => `${p.path}: ${p.reason}`)
                .join("; ");
            throw new DeviceHttpError(
                response.status,
                `commit rejected${problems ? ` (${problems})` : ""}: ${response.status}`
            );
        }
        return payload as DeployCommitResponse;
    }

    /** Discards the inactive slot. Best effort — never masks the original error. */
    async abortDeploy(deployId: string): Promise<void> {
        if (this.openDeploy?.deployId === deployId) this.openDeploy = null;
        try {
            await fetch(restUrl(`deploy/${deployId}/abort`, this.deviceIp), {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: "{}",
                signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
            });
        } catch {
            /* the slot is discarded on the next begin anyway */
        }
    }

    /**
     * All-or-nothing deploy of a whole project.
     *
     * Throws if the set does not fit, if any file is rejected, or if commit
     * fails; in every failure case the previously active screen set is
     * untouched. Returns the commit response, which carries the new revision.
     */
    async deployTransactional(
        projectJson: Record<string, unknown>,
        revision: number,
        startScreen: string,
        onProgress?: (p: DeployProgress) => void
    ): Promise<DeployCommitResponse> {
        const images = this.extractDeviceImages(projectJson);
        const deviceScreens = transformToDeviceJson(projectJson as any);
        const screens = Object.entries(deviceScreens);

        const imageBodies = images.map((img) => ({
            path: `images/${img.name}`,
            body: JSON.stringify({ name: img.name, data_base64: img.data_base64 }),
        }));
        const screenBodies = screens.map(([name, screen]) => ({
            path: `screens/${name}`,
            body: JSON.stringify(screen),
        }));
        const all = [...imageBodies, ...screenBodies];
        const totalBytes = all.reduce((n, f) => n + f.body.length, 0);

        /* The device stores each file as <area>/<name>.json, accepts only
           [A-Za-z0-9_-] and refuses a stored path over 56 bytes with a 500, so
           fail before opening a transaction rather than half-way through one. */
        const badNames = all
            .filter((f) => {
                const area = f.path.startsWith("screens/") ? "screen" : "image";
                const name = f.path.replace(/^(screens|images)\//, "");
                return !storableName(NAME_MAX[area]).test(name);
            })
            .map((f) => f.path);
        if (badNames.length > 0) {
            throw new Error(
                `These names cannot be stored on the device (use letters, digits, "_" or "-"; ` +
                    `a screen name may be ${NAME_MAX.screen} characters and an image name ` +
                    `${NAME_MAX.image}, so that <area>/<name>.json stays within ` +
                    `${STORED_PATH_MAX} bytes): ${badNames.join(", ")}`
            );
        }

        /* An image body the device cannot decode is stored with 200 and then
           drawn as nothing, so refuse it while there is still nothing staged. */
        const badImages = findInvalidImageBodies(images);
        if (badImages.length > 0) {
            throw new Error(describeInvalidImageBodies(badImages));
        }

        /* A transaction interrupted in transit still holds this revision's files
           in the inactive slot, so continue it instead of opening a second one
           (`begin` would answer 409 deploy_in_progress anyway). Only when the set
           is byte-for-byte the one that was being staged: an edit since then
           would otherwise commit a mix of old and new files. */
        const fingerprint = setFingerprint(all);
        const resuming =
            this.openDeploy &&
            this.openDeploy.revision === revision &&
            this.openDeploy.fingerprint === fingerprint
                ? this.openDeploy
                : null;
        if (!resuming && this.openDeploy) {
            await this.discardResumeableDeploy();
        }
        if (resuming) {
            onProgress?.({
                phase: "begin",
                done: resuming.staged.length,
                total: all.length,
                label: `resuming ${resuming.staged.length}/${all.length} files already on the device`,
            });
        }

        onProgress?.({ phase: "capacity", done: 0, total: all.length, label: "checking space" });
        const cap = await this.getCapacity();
        /* `slot_free` is the slot accounting's estimate and can exceed what the
           partition can actually take — measured 1,649,256 B in the slot against
           1,404,596 B writable, and the sixth 262,039 B stage then failed on a
           full partition with 339,603 B still reported free (N20). Bound the set
           by whichever is smaller. */
        const usable = Math.min(cap.slot_free, cap.free) - cap.reserved;
        if (totalBytes > usable) {
            throw new Error(
                `Screen set needs ${totalBytes} B but the device has ${usable} B usable ` +
                    `(free ${cap.free}, reserved ${cap.reserved})`
            );
        }

        /* Per-file cap, checked before `begin` opens a slot: the staging PUT is
           what answers 413, and by then the whole set has been uploaded. */
        const oversized = findOversizedFiles(all, cap.max_file);
        if (oversized.length > 0) {
            throw new Error(describeOversizedFiles(oversized, cap.max_file));
        }

        onProgress?.({
            phase: "begin",
            done: resuming?.staged.length ?? 0,
            total: all.length,
            label: resuming
                ? `continuing transaction ${resuming.deployId}`
                : `opening transaction for revision ${revision}`,
        });
        const begin = resuming
            ? { deploy_id: resuming.deployId, slot: resuming.slot, revision, resume_from: resuming.staged }
            : await this.beginDeploy(revision, startScreen, {
                  files: all.length,
                  bytes: totalBytes,
              });

        /* `resume_from` is the device's own list of files it already holds; the
           client's is a fallback for firmware that returns it empty. */
        const alreadyStaged = new Set<string>([
            ...(Array.isArray(begin.resume_from) ? begin.resume_from : []),
            ...(resuming?.staged ?? []),
        ]);
        const staged: string[] = [...alreadyStaged];
        this.openDeploy = {
            deployId: begin.deploy_id,
            revision,
            slot: begin.slot,
            staged,
            totalFiles: all.length,
            fingerprint,
        };

        try {
            let done = alreadyStaged.size;
            for (const file of all) {
                if (alreadyStaged.has(file.path)) continue;
                await this.stageFile(begin.deploy_id, file.path, file.body);
                alreadyStaged.add(file.path);
                staged.push(file.path);
                done = alreadyStaged.size;
                onProgress?.({ phase: "stage", done, total: all.length, label: file.path });
            }

            onProgress?.({
                phase: "commit",
                done,
                total: all.length,
                label: "validating and activating",
            });

            /* TC-169: the device has no idea what the whole project is — a one-screen,
               self-consistent set would be activated and every other screen lost. Refuse
               to commit unless every exported file is in the transaction. */
            const missing = findUnstagedFiles(all, staged);
            if (missing.length > 0) {
                /* No resume: the set itself is incomplete. The catch below aborts the slot. */
                this.openDeploy = null;
                throw new Error(
                    `Refusing to commit a partial set: ${missing.length} of ${all.length} ` +
                        `files were not staged (${missing.slice(0, 5).join(", ")}` +
                        `${missing.length > 5 ? " …" : ""})`
                );
            }

            const commit = await this.commitDeploy(begin.deploy_id);

            /* 200 means persisted; the panel paints on the next LCD iteration.
               `applied` is advisory and false until the renderer exists. */
            onProgress?.({
                phase: "verify",
                done,
                total: all.length,
                label: `device now reports revision ${commit.revision}`,
            });
            onProgress?.({ phase: "done", done, total: all.length, label: "deployed" });
            this.openDeploy = null;
            return commit;
        } catch (err: any) {
            const rejected = err instanceof DeviceHttpError;
            if (rejected) {
                /* The device refused a file or the commit: the set itself is
                   wrong, so discard the slot rather than leaving it half-filled. */
                this.openDeploy = null;
                await this.abortDeploy(begin.deploy_id);
                throw err;
            }
            /*
             * Transport failure (timeout, reset connection, device busy): the
             * files already accepted are still in the inactive slot. Keep the
             * transaction and say so — the next deploy continues from here
             * instead of re-uploading 38 files over a slow link.
             */
            const resume = this.openDeploy;
            if (resume) {
                resume.staged = [...new Set(resume.staged)];
                throw new Error(
                    `${err?.message || err} — the deploy stopped after ` +
                        `${resume.staged.length}/${all.length} files. Deploy again to continue ` +
                        `from there (the staged files are kept for revision ${revision}).`
                );
            }
            await this.abortDeploy(begin.deploy_id);
            throw err;
        }
    }

    /** The transaction a failed deploy left open, if any (drives the "resume" hint). */
    getResumeableDeploy(): ResumeableDeploy | null {
        return this.openDeploy ? { ...this.openDeploy, staged: [...this.openDeploy.staged] } : null;
    }

    /** Drop a remembered transaction (user chose to start over, or the slot changed). */
    async discardResumeableDeploy(): Promise<void> {
        const open = this.openDeploy;
        this.openDeploy = null;
        if (open) await this.abortDeploy(open.deployId);
    }

    private async restDeployAll(
        screens: { name: string; json: DeviceScreen }[]
    ): Promise<DeployAllResponse> {
        const response = await fetch(
            restUrl("screens", this.deviceIp),
            {
                method: "PUT",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ screens }),
                signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
            }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}`);
        }
        return response.json();
    }

    // ── BACnet fallback removed — direct REST only ─────────────────────────
    // private async bacnetDeployAll(
    //     screens: { name: string; json: DeviceScreen }[]
    // ): Promise<DeployAllResponse> {
    //     const response = await fetch(
    //         `/api/eez-device/screens/push/${this.panelId}`,
    //         {
    //             method: "POST",
    //             headers: { "Content-Type": "application/json" },
    //             body: JSON.stringify({
    //                 serial_number: this.serialNumber,
    //                 screens,
    //             }),
    //             signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    //         }
    //     );
    //     if (!response.ok) {
    //         throw new Error(`T3000 returned ${response.status}`);
    //     }
    //     return response.json();
    // }

    // ── Image Generation & Push ───────────────────────────────────

    /**
     * Generate device image JSON from the project's bitmap list.
     *
     * Each project bitmap is `{ name, image: "data:image/png;base64,..." }`.
     * Produces the same shape the device returns on image pull, so the screen
     * JSON (which references bitmaps by name) resolves on the device.
     */
    extractDeviceImages(projectJson: Record<string, unknown>): DeviceImageJson[] {
        const bitmaps = (projectJson.bitmaps as any[]) || [];
        const images: DeviceImageJson[] = [];
        for (const bmp of bitmaps) {
            const name: string | undefined = bmp?.name;
            const image: unknown = bmp?.image;
            if (!name || typeof image !== "string" || !image) continue;

            const m = image.match(/^data:image\/(png|jpeg|jpg|gif|bmp);base64,(.+)$/);
            if (!m) continue; // file-path bitmaps can't be read in-browser — skip

            const dataBase64 = m[2].trim();
            const { width, height } = pngDimensionsFromBase64(dataBase64);
            const colorFormat =
                (projectJson as any).settings?.general?.colorFormat || "NATIVE_WITH_ALPHA";

            images.push({
                name,
                width,
                height,
                color_format: colorFormat,
                png_base64: dataBase64,
                data_base64: dataBase64,
                image: `data:image/${m[1]};base64,${dataBase64}`,
            });
        }
        return images;
    }

    /**
     * Push generated image JSON to the device.
     * REST: POST http://<ip>/api/eez-device/images/push  body {name,data_base64}
     * (device API is single-device — no panelId segment needed)
     */
    async pushImages(
        images: DeviceImageJson[]
    ): Promise<{ deployed: number; failed: number; failures: ImagePushFailure[] }> {
        let deployed = 0;
        const failures: ImagePushFailure[] = [];
        for (const img of images) {
            try {
                // Direct REST only — BACnet fallback removed.
                await this.restPushImage(img);
                deployed++;
            } catch (e: any) {
                failures.push({
                    name: img.name,
                    reason: e?.message || String(e),
                    bytes: img.data_base64?.length ?? 0,
                });
            }
        }
        return { deployed, failed: failures.length, failures };
    }

    private async restPushImage(img: DeviceImageJson): Promise<void> {
        // Device image API: POST /api/eez-device/images/push  body {name, data_base64}
        assertStorableName(img.name, "image");
        const body = JSON.stringify({ name: img.name, data_base64: img.data_base64 });
        /* A body that is not base64 comes back 200 and is stored, then never
           decodes — the panel shows nothing and no step reports a failure. */
        const undecodable = findInvalidImageBodies([img]);
        if (undecodable.length > 0) {
            throw new Error(describeInvalidImageBodies(undecodable));
        }
        /*
         * `images/push` stores whatever it is given: it does not apply the
         * per-file cap the staging PUT enforces, so an oversized PNG is reported
         * as deployed and then draws nothing on the panel. Reject it here using
         * the limit the device itself reported.
         */
        if (body.length > this.perFileLimit) {
            throw new Error(
                `"${img.name}" is ${kb(body.length)} once base64-encoded, over the device's ` +
                    `${kb(this.perFileLimit)} per-file limit — it would be stored but never drawn. ` +
                    `Re-encode the PNG (palette, 256 colours).`
            );
        }
        let response: Response;
        try {
            response = await fetch(restUrl(`images/push`, this.deviceIp), {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body,
                signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
            });
        } catch (e: any) {
            /* Nothing came back: say so, and how big the payload was that never arrived. */
            throw new Error(`${describeFetchFailure(e)} (${kb(body.length)} payload)`);
        }
        if (!response.ok) {
            /**
             * The device's own sentence, e.g. `Failed to read body` — which is what a body over its
             * 512 KB `read_body_dynamic` cap looks like from here. `images/push` stores the JSON it is
             * given, so the payload size is the first thing to check.
             */
            throw new Error(
                `${await describeHttpFailure(response, "image push")} (${kb(body.length)} payload)`
            );
        }
    }

    // ── BACnet fallback removed — direct REST only ─────────────────────────
    // private async bacnetPushImage(img: DeviceImageJson): Promise<void> {
    //     const response = await fetch(
    //         `/api/eez-device/images/push/${this.panelId}`,
    //         {
    //             method: "POST",
    //             headers: { "Content-Type": "application/json" },
    //             body: JSON.stringify({ name: img.name, data_base64: img.data_base64 }),
    //             signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    //         }
    //     );
    //     if (!response.ok) {
    //         throw new Error(`T3000 returned ${response.status}`);
    //     }
    // }

    /**
     * Pull a stored image (bitmap) from the device by name.
     * REST: GET http://<ip>/api/eez-device/images/pull/:name
     * (device API is single-device — no panelId segment needed)
     */
    async pullImage(name: string): Promise<{ name?: string; data_base64?: string }> {
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }
        const response = await fetch(
            restUrl(`images/pull/${encodeURIComponent(name)}`, this.deviceIp),
            { signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS) }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}`);
        }
        return response.json();
    }

    // ── Single Screen ─────────────────────────────────────────────

    /** Load a single screen by name. */
    async loadScreen(name: string): Promise<FirmwareScreen> {
        // Direct REST only — BACnet fallback removed.
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }

        const response = await fetch(
            restUrl(`screens/${encodeURIComponent(name)}`, this.deviceIp),
            { signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS) }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}`);
        }
        return response.json();
    }

    /**
     * Load a screen, returning null when the device has no JSON for it (404).
     * Lets the importer tell "this screen is absent" from "the device is broken".
     */
    async loadScreenOrNull(name: string): Promise<FirmwareScreen | null> {
        try {
            return await this.loadScreen(name);
        } catch (e: any) {
            if (/\b404\b/.test(String(e?.message ?? ""))) return null;
            throw e;
        }
    }

    /** Deploy a single screen by name. */
    async deployScreen(name: string, json: DeviceScreen): Promise<DeployScreenResponse> {        // Direct REST only — BACnet fallback removed.
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }

        assertStorableName(name, "screen");
        const body = JSON.stringify({ json });
        if (body.length > this.perFileLimit) {
            throw new Error(
                `screen "${name}" is ${kb(body.length)}, over the device's ${kb(this.perFileLimit)} ` +
                    `per-file limit — split it or remove a widget, then deploy again.`
            );
        }

        const response = await fetch(
            restUrl(`screens/${encodeURIComponent(name)}`, this.deviceIp),
            {
                method: "PUT",
                headers: { "Content-Type": "application/json" },
                body,
                signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
            }
        );
        if (!response.ok) {
            throw new Error(
                await describeHttpFailure(response, `screen "${name}"`)
            );
        }
        return response.json();
    }

    // ── Delta Updates (PATCH) ────────────────────────────────────

    /**
     * Send a delta (PATCH) update — only changed key paths.
     * REST: PATCH http://<ip>/api/eez-device/screens/:name
     * (direct REST only — no BACnet delta)
     */
    async patchScreen(name: string, changes: DeltaChange[]): Promise<PatchResponse> {
        if (this.mode !== "rest") {
            // Delta updates require the device REST API (direct REST is the only transport).
            throw new Error("Device not connected via REST API");
        }

        const response = await fetch(
            restUrl(`screens/${encodeURIComponent(name)}`, this.deviceIp),
            {
                method: "PATCH",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ changes }),
                signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
            }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}`);
        }
        return response.json();
    }

    /**
     * Send a delta update for a single widget.
     * REST: PATCH /api/v1/screens/:name/widgets/:id
     */
    async patchWidget(
        screenName: string,
        widgetId: string,
        changes: DeltaChange[]
    ): Promise<PatchResponse> {
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }

        const response = await fetch(
            restUrl(`screens/${encodeURIComponent(screenName)}/widgets/${encodeURIComponent(widgetId)}`, this.deviceIp),
            {
                method: "PATCH",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ changes }),
                signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
            }
        );
        if (!response.ok) {
            throw new Error(`Device returned ${response.status}`);
        }
        return response.json();
    }

    // ── Factory reset ────────────────────────────────────────────

    /**
     * Restore the device's UI to the firmware's **factory defaults**.
     *
     * REST: `POST http://<ip>/api/eez-device/reset-defaults`
     *
     * No body and nothing to select: the device formats its `screen_data` SPIFFS
     * partition and re-seeds the screens/images embedded in its own build
     * (`temco_dynamic_display/DefaultScreens` + `DefaultImages`). The request
     * therefore destroys every user-deployed screen and image on that device —
     * the studio side is untouched, and the way back is a normal deploy.
     *
     * Formatting flash plus 35 file writes takes seconds, so this uses the
     * deploy budget, not the general request timeout. Sibling URIs
     * (`set-default-screens`, `load-default-screens`) do the same thing.
     */
    async resetToDefaults(): Promise<ResetDefaultsResponse> {
        if (this.mode !== "rest") {
            throw new Error("Device not connected via REST API");
        }

        const response = await fetch(restUrl("reset-defaults", this.deviceIp), {
            method: "POST",
            signal: AbortSignal.timeout(DEPLOY_TIMEOUT_MS),
        });
        // The device answers JSON on success/failure, but the local proxy answers
        // a 502 with its own JSON — read the body first so neither message is lost.
        const text = await response.text();
        let parsed: any = null;
        try {
            parsed = text ? JSON.parse(text) : null;
        } catch {
            parsed = null;
        }
        if (!response.ok || parsed?.status === "error") {
            throw new Error(
                parsed?.message ||
                    (response.ok ? "Device reported a reset failure" : `Device returned ${response.status}`)
            );
        }
        return (parsed ?? { status: "ok" }) as ResetDefaultsResponse;
    }

    // ── Utility ───────────────────────────────────────────────────

    /**
     * Convert loaded firmware screens into a .eez-project object
     * (reusing firmware-loader.ts).
     */
    screensToProject(screens: FirmwareScreen[]): Record<string, unknown> {
        return firmwareToProject(screens, {
            panel_name: `Device ${this.deviceIp}`,
            serial_number: this.serialNumber,
        }) as unknown as Record<string, unknown>;
    }
}

// ═══════════════════════════════════════════════════════════════════
// Singleton
// ═══════════════════════════════════════════════════════════════════

/** Shared client instance for the EEZ Editor. Call `connect()` before use. */
export const deviceClient = new DeviceRestClient();
