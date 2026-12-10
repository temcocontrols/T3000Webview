/**
 * image-size.ts — the panel's bitmap budget, in one place.
 *
 * The firmware turns every bitmap into a C array, so an upload's size is not cosmetic: it is flash and
 * RAM. Measured on the reference panel (T3-TSTAT11-ESP), its 16 icons are 19–60 px and occupy ≈ 80 KB
 * as ARGB8888 arrays, while a single 512×512 image would occupy 512 × 512 × 4 = ≈ 1 MB — 13× the whole
 * icon set — on a 480×320 screen.
 *
 * Used by the New Bitmap dialog (size buttons + live footprint), by the drag & drop path, and by the
 * bitmap editor.
 */

/** Size presets offered in the New Bitmap dialog. */
export const BITMAP_SIZE_OPTIONS = [16, 32, 64] as const;

/** Preselected size: the largest icon on the reference panel is 38×60, so 64 keeps arrows intact. */
export const DEFAULT_BITMAP_SIZE_PX = 64;

/** Anything at or below this is considered "already an icon". */
export const MAX_BITMAP_SIZE_PX = 64;

/**
 * What the 16 icons already on the reference panel (T3-TSTAT11-ESP, 19–60 px each) occupy as decoded
 * ARGB8888 pixels — the yardstick the dialog warns against.
 */
export const ICON_SET_FOOTPRINT_KB = 80;

/**
 * The panel's LVGL image cache, i.e. how much decoded image RAM it can hold at once.
 *
 * This is the firmware's `CONFIG_LV_CACHE_DEF_SIZE` (1 MB in the ESP32 build). LODEPNG decodes every
 * bitmap to 32-bit pixels before it can be drawn, and an image whose decoded size does not fit is never
 * displayed — so this number, not the file size, decides whether a bitmap can be used. Keep in sync with
 * the firmware if that value changes.
 */
export const PANEL_IMAGE_CACHE_KB = 1024;

/**
 * Largest request body the panel's REST server reads for one bitmap upload.
 *
 * This is the firmware's own ceiling, not a UI preference: `read_body_dynamic()`
 * (`components/temco_dynamic_display/src/dynamic_display_api.c:88`) refuses anything above 512 KB, and
 * `image_push_handler()` then answers the generic `400 {"message":"Failed to read body"}`. The body is
 * `{"name":"…","data_base64":"…"}` — the image as base64 — so the file has to be smaller than this.
 */
export const MAX_BITMAP_PUSH_BYTES = 512 * 1024;

/** Room the JSON wrapper around the base64 text takes in that body. */
export const PUSH_JSON_OVERHEAD_BYTES = 128;

/**
 * Largest *file* one bitmap can be, in bytes.
 *
 * base64 turns `n` bytes into 4·⌈n/3⌉, so with the wrapper above a ≈384 KB file is the biggest the panel
 * accepts. Anything larger is refused here, with an explanation, instead of being pushed and rejected by
 * the device.
 */
export const MAX_BITMAP_FILE_BYTES = Math.floor(
    ((MAX_BITMAP_PUSH_BYTES - PUSH_JSON_OVERHEAD_BYTES) * 3) / 4
);

/** base64 length of `bytes` bytes: 4·⌈n/3⌉. */
export function base64Length(bytes: number): number {
    return 4 * Math.ceil(bytes / 3);
}

/** The part of a `data:` URL that actually travels in the upload body (its base64 text). */
export function payloadBytes(dataUrl: string): number {
    const comma = dataUrl.indexOf(",");
    return comma < 0 ? dataUrl.length : dataUrl.length - comma - 1;
}

/** Would the panel refuse this image because the upload body would be too big? */
export function exceedsPushBudget(dataUrl: string): boolean {
    return PUSH_JSON_OVERHEAD_BYTES + payloadBytes(dataUrl) > MAX_BITMAP_PUSH_BYTES;
}

/** One wording for every picker: the 512 KB body cap, expressed as a file limit. */
export const PUSH_BUDGET_HINT =
    `the panel reads at most ${formatBytes(MAX_BITMAP_PUSH_BYTES)} of upload body per bitmap, ` +
    `so one file must stay under ${formatBytes(MAX_BITMAP_FILE_BYTES)}`;

/** `"photo.png" is 1.2 MB (1.6 MB once base64-encoded) — … Shrink the file and pick it again.` */
export function oversizeFileMessage(fileName: string, bytes: number): string {
    return `"${fileName}" is ${formatBytes(bytes)} (${formatBytes(
        base64Length(bytes)
    )} once base64-encoded) — ${PUSH_BUDGET_HINT}. Shrink the file and pick it again.`;
}

/** The picked file was small enough but the stored version is not: `The 480×320 version is …`. */
export function oversizeEncodedMessage(what: string, dataUrl: string): string {
    return `${what} is ${formatBytes(
        payloadBytes(dataUrl)
    )} once base64-encoded — ${PUSH_BUDGET_HINT}. Pick a smaller size.`;
}

/** `number` = a square preset, `"screen"` = fit the panel display, `"original"` = keep the file as is. */
export type BitmapSizeChoice = number | "screen" | "original";

export interface ImageSize {
    width: number;
    height: number;
}

/**
 * RAM a bitmap of this size costs once decoded, in KB.
 *
 * Every pixel becomes 32 bits (ARGB8888) inside the panel's LVGL image cache, whatever the file size or
 * PNG colour type — this is the figure that decides whether the image can be displayed at all.
 */
export function decodedImageKb(width: number, height: number): number {
    return Math.round((width * height * 4) / 1024);
}

/** `820 B` / `3.7 KB` / `12 KB` / `1.2 MB` — for the dialog's size line and the "Original" limit. */
export function formatBytes(bytes: number): string {
    if (bytes < 1024) {
        return `${bytes} B`;
    }
    const kb = bytes / 1024;
    if (kb >= 1024) {
        return `${(kb / 1024).toFixed(1)} MB`;
    }
    if (kb >= 10 || Number.isInteger(kb)) {
        return `${Math.round(kb)} KB`;
    }
    return `${kb.toFixed(1)} KB`;
}

export function loadImageElement(dataUrl: string): Promise<HTMLImageElement> {
    return new Promise((resolve, reject) => {
        const image = new Image();
        image.onload = () => resolve(image);
        image.onerror = () =>
            reject(new Error("The image could not be decoded."));
        image.src = dataUrl;
    });
}

/**
 * Redraw a `data:` image so it fits inside `boxWidth × boxHeight`, keeping the aspect ratio.
 *
 * Returns `undefined` when nothing had to change (already small enough, not a data URL, or the image
 * could not be decoded) so callers can keep the original bytes untouched.
 */
export async function fitDataUrlToBox(
    dataUrl: string,
    boxWidth: number,
    boxHeight: number
): Promise<{ dataUrl: string; from: ImageSize; to: ImageSize } | undefined> {
    if (!dataUrl.startsWith("data:")) {
        return undefined;
    }

    let image: HTMLImageElement;
    try {
        image = await loadImageElement(dataUrl);
    } catch {
        return undefined;
    }

    const from: ImageSize = {
        width: image.naturalWidth,
        height: image.naturalHeight
    };
    if (!from.width || !from.height) {
        return undefined;
    }

    const scale = Math.min(boxWidth / from.width, boxHeight / from.height);
    if (scale >= 1) {
        return undefined;
    }

    const to: ImageSize = {
        width: Math.max(1, Math.round(from.width * scale)),
        height: Math.max(1, Math.round(from.height * scale))
    };

    const canvas = document.createElement("canvas");
    canvas.width = to.width;
    canvas.height = to.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
        return undefined;
    }
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(image, 0, 0, to.width, to.height);

    return { dataUrl: canvas.toDataURL("image/png"), from, to };
}

/** Square preset: the image is fitted inside a `maxPx × maxPx` box. */
export async function shrinkDataUrlToFit(
    dataUrl: string,
    maxPx: number
): Promise<{ dataUrl: string; from: ImageSize; to: ImageSize } | undefined> {
    return fitDataUrlToBox(dataUrl, maxPx, maxPx);
}

/** `512×512` — for messages and the dialog's size line. */
export const formatSize = (size: ImageSize) => `${size.width}×${size.height}`;
