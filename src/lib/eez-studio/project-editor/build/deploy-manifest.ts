/**
 * deploy-manifest.ts — shared deploy-manifest hashing + payload builder.
 *
 * Single source of truth for how screens/images are hashed so the deploy
 * change-detection is byte-for-byte identical everywhere it is used:
 *
 *   - "Load from device" (device-import.ts) SEEDS a deploy-manifest.json
 *     baseline right after import — the device already has exactly what was
 *     loaded — so the FIRST "Deploy to Device" is incremental (a no-op when
 *     nothing changed, otherwise only the edited screens/images get pushed)
 *     instead of an unconditional full push of every screen.
 *   - The deploy pipeline (deployService.ts) diffs against that manifest on
 *     every deploy and refreshes it after a fully successful push.
 *
 * If these hashes ever drifted between the two call sites, every screen would
 * look "changed" on the next deploy, so both import and export must use these
 * helpers (never a private copy).
 */

/**
 * The manifest module stays free of static imports from the EEZ editor graph so
 * the hashing/building helpers can be unit-tested standalone; only the
 * invalidate helper below needs to write, and it loads the writer lazily.
 */

/** Deterministic content signature (length + FNV-1a) used to diff deploys.
 *  Only used to decide whether a screen/image actually changed since the last
 *  successful deploy — not a cryptographic hash. */
export function contentSignature(text: string): string {
    let h = 0x811c9dc5;
    for (let i = 0; i < text.length; i++) {
        h ^= text.charCodeAt(i);
        h = (h * 0x01000193) >>> 0;
    }
    return `${text.length}:${h.toString(16)}`;
}

/** Recursively sort object keys (arrays keep their order) so two objects with
 *  the same content but different key order hash identically. */
export function canonicalize(value: any): any {
    if (Array.isArray(value)) {
        return value.map(canonicalize);
    }
    if (value && typeof value === "object") {
        const out: Record<string, any> = {};
        for (const key of Object.keys(value).sort()) {
            out[key] = canonicalize(value[key]);
        }
        return out;
    }
    return value;
}

/** Order-insensitive signature for an object/array tree. Used to compare a
 *  screen exported by firmware-export against the raw screen JSON the device
 *  returned during "Load from device" — the two may carry the same content but
 *  in a different key order, so an order-sensitive hash would report every
 *  screen as "changed" and force a full deploy. */
export function canonicalSignature(value: any): string {
    return contentSignature(JSON.stringify(canonicalize(value)));
}

export interface DeployManifestImage {
    name: string;
    width?: number;
    height?: number;
    color_format?: number | string;
}

/**
 * Hash scheme stored in `deploy-manifest.json`. The deploy only trusts a
 * manifest carrying this version — anything else reads as "no baseline" and
 * triggers a full push (see `INVALIDATED_MANIFEST_HASH_VERSION`). Bump it
 * whenever a screen/image hash input changes shape.
 */
export const MANIFEST_HASH_VERSION = 2;

export interface DeployManifestJson {
    hashVersion: number;
    exportedAt: string;
    /**
     * Active screen-set revision the device reported when this baseline was
     * taken (0 after a factory reset — see `isBaselineStale`). Absent when the
     * firmware has no `device/status`.
     */
    revision?: number;
    serialNumber?: number;
    panelId?: number;
    screenCount: number;
    imageCount: number;
    screens: string[];
    images: DeployManifestImage[];
    screenHashes: Record<string, string>;
    imageHashes: Record<string, string>;
}

/** Build the deploy-manifest.json payload from an exported device JSON +
 *  image list. The deploy pipeline refreshes this same shape after a fully
 *  successful push; device-import uses it to seed the baseline after
 *  "Load from device". */
export function buildDeployManifest(opts: {
    /** transformToDeviceJson(project) output: native screens keyed by name. */
    screens: Record<string, unknown>;
    /** extractDeviceImages(project) output (data_base64 hashed per image). */
    images: {
        name: string;
        width?: number;
        height?: number;
        color_format?: number | string;
        data_base64?: string;
    }[];
    serialNumber?: number;
    panelId?: number;
    /** `device/status` revision at the time of the import (optional). */
    revision?: number;
}): DeployManifestJson {
    const screenNames = Object.keys(opts.screens);
    const screenHashes: Record<string, string> = {};
    for (const [name, data] of Object.entries(opts.screens)) {
        // Canonical (order-insensitive) — the deploy hashes the same content the
        // same way, so a seeded baseline must not depend on key order.
        screenHashes[name] = canonicalSignature(data);
    }
    const imageHashes: Record<string, string> = {};
    for (const img of opts.images) {
        if (typeof img.data_base64 === "string") {
            imageHashes[img.name] = contentSignature(img.data_base64);
        }
    }
    return {
        hashVersion: MANIFEST_HASH_VERSION,
        exportedAt: new Date().toISOString(),
        revision: opts.revision,
        serialNumber: opts.serialNumber,
        panelId: opts.panelId,
        screenCount: screenNames.length,
        imageCount: opts.images.length,
        screens: screenNames,
        images: opts.images.map((i) => ({
            name: i.name,
            width: i.width,
            height: i.height,
            color_format: i.color_format,
        })),
        screenHashes,
        imageHashes,
    };
}

/**
 * Hash version written when an existing baseline must be **discarded**.
 *
 * `deployService` only trusts a manifest carrying its own `hashVersion` (2) —
 * anything else is read as "there is no baseline" and the next deploy becomes a
 * full push. That is exactly what a device factory reset needs: the device no
 * longer holds what the manifest claims, so a diff-based deploy would push only
 * the screens that changed on the PC and silently leave the device's factory
 * screens in place for everything else.
 */
export const INVALIDATED_MANIFEST_HASH_VERSION = 0;

/** Overwrite a deploy manifest with the "no baseline" marker (see above). */
export async function invalidateDeployManifest(
    manifestPath: string,
    reason: string
): Promise<void> {
    const { writeTextFile } = await import("./build");
    await writeTextFile(
        manifestPath,
        JSON.stringify(
            {
                hashVersion: INVALIDATED_MANIFEST_HASH_VERSION,
                invalidated: true,
                invalidatedAt: new Date().toISOString(),
                reason,
            },
            null,
            2
        )
    );
}
