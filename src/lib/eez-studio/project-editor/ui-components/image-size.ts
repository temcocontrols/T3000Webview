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
 * What the 16 icons already on the reference panel (T3-TSTAT11-ESP, 19–60 px each) occupy once the
 * firmware turns them into ARGB8888 arrays — the yardstick the dialog warns against.
 */
export const ICON_SET_FOOTPRINT_KB = 80;

/**
 * Largest *file* an image may keep when the user asks for "Original" instead of a preset.
 *
 * The same 16 panel icons weigh 14.3 KB as PNG files (≈ 0.9 KB each), so 5 KB is already generous for a
 * single icon; beyond it the upload is a photo, not an icon, and it is no longer something to store as is.
 */
export const MAX_ORIGINAL_IMAGE_BYTES = 5 * 1024;

export interface ImageSize {
    width: number;
    height: number;
}

/** Bytes an ARGB8888 bitmap of this size costs on the device, in KB. */
export function bitmapFootprintKb(width: number, height: number): number {
    return Math.round((width * height * 4) / 1024);
}

/** `820 B` / `3.7 KB` / `12 KB` — for the dialog's size line and the "Original" limit. */
export function formatBytes(bytes: number): string {
    if (bytes < 1024) {
        return `${bytes} B`;
    }
    const kb = bytes / 1024;
    if (kb >= 10 || Number.isInteger(kb)) {
        return `${Math.round(kb)} KB`;
    }
    return `${kb.toFixed(1)} KB`;
}

/**
 * "Original" is only offered for images that are already icon-sized. Above either limit the image has to
 * be shrunk, because the panel cannot scale it afterwards: the firmware always draws a bitmap at its
 * natural size, and every pixel costs 4 bytes of flash.
 */
export function isOriginalAllowed(image: {
    width: number;
    height: number;
    bytes: number;
}): boolean {
    return (
        Math.max(image.width, image.height) <= MAX_BITMAP_SIZE_PX &&
        image.bytes <= MAX_ORIGINAL_IMAGE_BYTES
    );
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
 * Redraw a `data:` image so its longest side is `maxPx`, keeping the aspect ratio.
 *
 * Returns `undefined` when nothing had to change (already small enough, not a data URL, or the image
 * could not be decoded) so callers can keep the original bytes untouched.
 */
export async function shrinkDataUrlToFit(
    dataUrl: string,
    maxPx: number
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
    const longest = Math.max(from.width, from.height);
    if (longest <= maxPx) {
        return undefined;
    }

    const scale = maxPx / longest;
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

/** `512×512` — for messages and the dialog's size line. */
export const formatSize = (size: ImageSize) => `${size.width}×${size.height}`;
