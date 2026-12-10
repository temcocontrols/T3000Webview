/**
 * LVGL 9 SVG renderer — pointer → widget model index.
 *
 * ADDITIVE: new file (extracted from `LVGLSvgPage.tsx`), and **dependency-free**: the object-id
 * resolver is injected, so the index can be unit-tested against a fake page/project. That matters,
 * because the interesting failures here are all about *when* the model is read, not about the code
 * that reads it.
 *
 * WHY NOTHING IS CACHED EXCEPT THE POINTERS
 * -----------------------------------------
 * A widget's bitmap source and its design-time text exist only in the widget model — the LVGL dump
 * cannot see them. Two things made that model read go wrong in the designer:
 *
 * 1. The asset map was filled **once** (`if (imageData.size === 0)`) and never again. A fill that
 *    ran while the project's bitmap assets were still incomplete left every name it had not seen
 *    resolving to `undefined` for the lifetime of the surface — the widget painted, its PNG did
 *    not, and only a page switch (a brand-new index) brought it back.
 * 2. The per-pointer info (`img`, `text`) was computed once, at index-build time. A widget record
 *    read at the wrong moment kept that wrong answer until the next rebuild — and a rebuild the
 *    caller never asks for (the pointer set looked complete) never happened.
 *
 * So: the index caches only the **pointer → widget record** mapping, and every `lookup()` recomputes
 * the info from the live record. Asset misses are retried (throttled) instead of being remembered as
 * "missing forever", and a pointer the index does not know triggers a throttled rebuild + retry.
 * Worst case one frame of a missing bitmap; never a stuck one.
 */

import type { Page } from "project-editor/features/page/page";
import type { SceneWidgetInfo, SceneWidgetLookup } from "./scene-dump";

export interface WidgetIndex {
    lookup: SceneWidgetLookup;
    /** LVGL pointer → flow object id, filled in by the same pass. */
    flowObjectIds: Map<number, string>;
    /**
     * Throw the cached pointer map away and re-read every widget's `_lvglObj`.
     *
     * The editor re-creates the LVGL page whenever the model changes (a drag, a property edit), and
     * LVGL hands out *new* pointers for the re-created objects — so the index cannot be patched, its
     * keys are gone. Everything that maps a pointer to a widget depends on this: without the rebuild
     * the selection frame stops being drawn and a click stops selecting, silently, after the first
     * edit. Measured: one trusted drag moved the screen pointer from 4552104 to 4557240 and left all
     * four objects unmapped.
     */
    refresh: () => void;
    /**
     * Re-read the bitmaps' data URIs.
     *
     * The asset map only ever filled gaps, so replacing a bitmap's image (same name, new bytes) kept
     * resolving to the old data URI until the whole index was recreated — the editor showed the old
     * picture until the page was reloaded.
     */
    refreshAssets: () => void;
}

/** `getId(object)` — injected so this module does not depend on the project-editor core. */
export type ObjectIdOf = (object: unknown) => string | undefined;

/** The subset of an LVGL widget record this index reads. */
interface WidgetRecord {
    _lvglObj?: number;
    objID?: string;
    name?: string;
    type?: string;
    hidden?: boolean;
    text?: unknown;
    placeholder?: unknown;
    image?: unknown;
    imageReleased?: unknown;
    localStyles?: unknown;
}

/**
 * How long a rebuild of the pointer map is suppressed after one.
 *
 * A scene asks for every one of its objects, so an unknown pointer would otherwise rebuild the map
 * once per object — O(n²) per paint. One rebuild per window is enough to pick up a re-created tree.
 */
const POINTER_REBUILD_MS = 100;

/**
 * How long an unresolved asset name is remembered before the asset map is re-read.
 *
 * The name has to be re-tried (that is the bug this guards), but not on every paint: a bitmap that
 * genuinely is not in the project would otherwise walk the asset list twice a second, forever.
 */
const ASSET_MISS_REFILL_MS = 500;

/** `LVGLImageWidget` → `image`, `LVGLImgbuttonWidget` → `imgbutton`. */
function subTypeOf(className: string): string {
    return className.replace(/^LVGL/, "").replace(/Widget$/, "").toLowerCase();
}

/**
 * The bitmap a widget draws as its BACKGROUND: `bg_image_src` in LVGL 9, `bg_img_src`
 * in the project.
 *
 * Only the widget model has it. The LVGL state dump describes a background image
 * only when it is a SYMBOL (a font glyph), so a bitmap wallpaper is invisible to the
 * renderer unless it is read from here — which is why a screen imported from a device
 * used to draw its background as a flat colour.
 */
function backgroundImageName(record: WidgetRecord): string | undefined {
    const def = (record.localStyles as any)?.definition?.MAIN?.DEFAULT;
    const raw = def?.bg_img_src ?? def?.bg_image_src;
    return typeof raw === "string" && raw ? raw : undefined;
}

export function buildWidgetLookup(
    page: Page,
    project: unknown,
    getObjectId: ObjectIdOf,
    /**
     * Reported once per unresolvable asset name. Injected rather than imported so this module stays
     * free of the app's logging stack — and so the tests can assert the report without a transport.
     */
    onMissingAsset?: (name: string) => void
): WidgetIndex {
    let records: Map<number, WidgetRecord> | undefined;
    let lastPointerBuildAt = Number.NEGATIVE_INFINITY;

    /** widget `image` is an ASSET NAME (e.g. "wifisym"); this maps it to the bitmap data URI. */
    const imageData = new Map<string, string>();
    let lastAssetFillAt = Number.NEGATIVE_INFINITY;
    /** Asset names already reported as unresolvable, so the console says it once. */
    const reportedMissing = new Set<string>();

    /** Read the project's bitmap assets. Safe to call repeatedly; later reads fill in gaps. */
    const fillAssets = (): void => {
        lastAssetFillAt = Date.now();
        const maps = (project as { _assets?: { maps?: { name?: unknown } } })?._assets?.maps?.name as
            | { getAllObjectsOfType?: (type: string) => unknown[] }
            | undefined;
        // Same asset map the runtime uses in `preloadImages()`
        // (`project._assets.maps.name.getAllObjectsOfType("bitmaps")`).
        const bitmaps = typeof maps?.getAllObjectsOfType === "function"
            ? maps.getAllObjectsOfType("bitmaps")
            : [];
        for (const entry of bitmaps) {
            const record = entry as { name?: string; object?: { image?: unknown } };
            const data = record?.object?.image;
            if (record?.name && typeof data === "string" && data.length > 0) {
                imageData.set(record.name, data);
            }
        }
    };

    const resolveImageData = (name: string): string | undefined => {
        if (!name) {
            return undefined;
        }
        const cached = imageData.get(name);
        if (cached) {
            return cached;
        }
        // A miss is not terminal: the asset set is rebuilt with the project, and a fill that ran
        // while it was still incomplete must not poison every later paint.
        if (Date.now() - lastAssetFillAt < ASSET_MISS_REFILL_MS) {
            return undefined;
        }
        fillAssets();
        const resolved = imageData.get(name);
        if (!resolved && !reportedMissing.has(name)) {
            // One line per name per session: this is the only place that can tell "the project has
            // no such bitmap" apart from "the widget drew without one".
            reportedMissing.add(name);
            onMissingAsset?.(name);
        }
        return resolved;
    };

    const infoOf = (record: WidgetRecord): SceneWidgetInfo => {
        const info: SceneWidgetInfo = {};
        if (record.objID) {
            info.objId = record.objID;
        }
        const typeName = typeof record.type === "string" ? record.type : "";
        if (typeName) {
            info.type = subTypeOf(typeName);
        }
        if (record.name) {
            info.name = record.name;
        }
        if (record.hidden) {
            info.hidden = true;
        }
        // Labels (and the label children buttons are built from) expose `.text`. Font/colour come
        // from the LVGL dump; anything more specific is left to the fidelity work in P5.
        if (typeof record.text === "string" && record.text.length > 0) {
            info.text = { str: record.text };
        }
        /*
         * A textarea's placeholder string. LVGL draws it, in place of the text, whenever the
         * textarea's text is empty — and only the widget model knows the string, so without this
         * every empty textarea rendered as nothing (see `wireToScene`).
         */
        if (typeof record.placeholder === "string" && record.placeholder.length > 0) {
            info.placeholder = record.placeholder;
        }
        /*
         * Image sources. `LVGLImageWidget` carries `image`; `LVGLImgbuttonWidget` carries one per
         * state and "released" is the design-time default. Both are ASSET NAMES, so they must be
         * resolved to the bitmap's data URI before they can be an <image href>. Without this,
         * images silently never appeared — no <image> element was ever emitted.
         */
        if (typeName.indexOf("Image") !== -1 || typeName.indexOf("Imgbutton") !== -1) {
            const raw =
                (typeof record.image === "string" && record.image) ||
                (typeof record.imageReleased === "string" && record.imageReleased) ||
                "";
            const data = raw ? resolveImageData(raw) : undefined;
            if (data) {
                info.img = { srcId: data };
            }
        }
        /*
         * A background bitmap — the wallpaper of a screen imported from a device. Read
         * after the image widgets above so a component carrying both still draws its own
         * `image`. The source is an asset name, exactly like a widget's `image`.
         */
        if (!info.img) {
            const rawBg = backgroundImageName(record);
            const data = rawBg ? resolveImageData(rawBg) : undefined;
            if (data) {
                info.img = { srcId: data };
            }
        }
        return info;
    };

    const flowObjectIds = new Map<number, string>();

    const buildPointers = (): Map<number, WidgetRecord> => {
        lastPointerBuildAt = Date.now();
        const map = new Map<number, WidgetRecord>();
        // Rebuilt from scratch: `_lvglObj` addresses are reused across trees, so a stale id must not
        // survive onto a new pointer (selection would target the wrong object).
        flowObjectIds.clear();
        const widgets = (page as unknown as { _lvglWidgets?: unknown[] })._lvglWidgets ?? [];
        for (const widget of widgets) {
            const record = widget as WidgetRecord;
            const ptr = record._lvglObj;
            if (!ptr) {
                continue;
            }
            map.set(ptr, record);
            const id = getObjectId(widget);
            if (id) {
                flowObjectIds.set(ptr, id);
            }
        }
        return map;
    };

    const lookup: SceneWidgetLookup = ptr => {
        let record = records?.get(ptr);
        if (!record && Date.now() - lastPointerBuildAt >= POINTER_REBUILD_MS) {
            records = buildPointers();
            record = records.get(ptr);
        }
        return record ? infoOf(record) : undefined;
    };

    const refresh = (): void => {
        records = buildPointers();
    };

    /**
     * Throw away the cached asset URIs and read them again. Names that had been reported as missing are
     * forgotten too, so a bitmap that has just been added (or fixed) stops being "missing" at once.
     */
    const refreshAssets = (): void => {
        reportedMissing.clear();
        imageData.clear();
        fillAssets();
    };

    return { lookup, flowObjectIds, refresh, refreshAssets };
}
