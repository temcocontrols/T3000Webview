import { beforeEach, describe, expect, it } from "vitest";

import {
    BITMAP_SIZE_OPTIONS,
    DEFAULT_BITMAP_SIZE_PX,
    MAX_ORIGINAL_IMAGE_BYTES,
    bitmapFootprintKb,
    formatBytes,
    isOriginalAllowed,
    shrinkDataUrlToFit
} from "../../../src/lib/eez-studio/project-editor/ui-components/image-size";

/**
 * The bitmap size buttons are only safe if the resize itself is predictable: the device has no way to
 * scale an image widget (the firmware always draws a bitmap at its natural size), so whatever the
 * dialog stores is exactly what the panel shows. This pins the aspect-ratio rule, the flash footprint
 * arithmetic behind the "≈ N KB" line, and the limits that switch "Original" off.
 */

const DATA_URL = "data:image/png;base64,AAAA";

/** Minimal canvas/Image stubs: enough to observe the redraw without a DOM. */
function stubDom(
    naturalWidth: number,
    naturalHeight: number,
    drawn: number[][]
) {
    (globalThis as any).Image = class {
        naturalWidth = naturalWidth;
        naturalHeight = naturalHeight;
        onload: (() => void) | null = null;
        onerror: ((e?: any) => void) | null = null;
        set src(_value: string) {
            queueMicrotask(() => this.onload && this.onload());
        }
    };

    const canvas: any = {
        width: 0,
        height: 0,
        toDataURL: () => "data:image/png;base64,SHRUNK",
        getContext: () => ({
            imageSmoothingEnabled: false,
            imageSmoothingQuality: "",
            drawImage: (...args: any[]) => drawn.push(args)
        })
    };

    (globalThis as any).document = {
        createElement: () => canvas
    };
}

describe("bitmap footprint", () => {
    it("counts ARGB8888 bytes, the way the firmware stores a bitmap", () => {
        expect(bitmapFootprintKb(16, 16)).toBe(1);
        expect(bitmapFootprintKb(64, 64)).toBe(16);
        expect(bitmapFootprintKb(512, 512)).toBe(1024);
    });

    it("offers 16/32/64 with 64 preselected", () => {
        expect([...BITMAP_SIZE_OPTIONS]).toEqual([16, 32, 64]);
        expect(DEFAULT_BITMAP_SIZE_PX).toBe(64);
    });
});

describe("formatBytes", () => {
    it("stays in bytes below 1 KB", () => {
        expect(formatBytes(820)).toBe("820 B");
    });

    it("keeps one decimal for small KB values and rounds the rest", () => {
        expect(formatBytes(1.5 * 1024)).toBe("1.5 KB");
        expect(formatBytes(12.4 * 1024)).toBe("12 KB");
        expect(formatBytes(MAX_ORIGINAL_IMAGE_BYTES)).toBe("5 KB");
    });
});

describe("isOriginalAllowed", () => {
    const ok = { width: 32, height: 32, bytes: 900 };

    it("allows an image that is already icon-sized", () => {
        expect(isOriginalAllowed(ok)).toBe(true);
    });

    it("blocks a big picture", () => {
        expect(
            isOriginalAllowed({ width: 512, height: 512, bytes: 12 * 1024 })
        ).toBe(false);
    });

    it("blocks on pixels alone, even when the file is tiny", () => {
        expect(isOriginalAllowed({ width: 200, height: 20, bytes: 700 })).toBe(
            false
        );
    });

    it("blocks on file size alone, even at icon dimensions", () => {
        expect(
            isOriginalAllowed({ width: 64, height: 64, bytes: 9 * 1024 })
        ).toBe(false);
    });

    it("accepts exactly the limits", () => {
        expect(
            isOriginalAllowed({
                width: 64,
                height: 64,
                bytes: MAX_ORIGINAL_IMAGE_BYTES
            })
        ).toBe(true);
    });
});

describe("shrinkDataUrlToFit", () => {
    beforeEach(() => {
        stubDom(0, 0, []);
    });

    it("leaves an image that already fits alone", async () => {
        stubDom(32, 32, []);
        await expect(shrinkDataUrlToFit(DATA_URL, 64)).resolves.toBeUndefined();
    });

    it("leaves a file path alone (nothing to measure)", async () => {
        await expect(
            shrinkDataUrlToFit("C:/icons/arrow.png", 64)
        ).resolves.toBeUndefined();
    });

    it("scales the longest side and keeps the aspect ratio", async () => {
        const drawn: number[][] = [];
        stubDom(512, 256, drawn);

        const shrunk = await shrinkDataUrlToFit(DATA_URL, 64);

        expect(shrunk?.to).toEqual({ width: 64, height: 32 });
        expect(shrunk?.from).toEqual({ width: 512, height: 256 });
        expect(shrunk?.dataUrl).toBe("data:image/png;base64,SHRUNK");
        expect(drawn).toEqual([[expect.anything(), 0, 0, 64, 32]]);
    });

    it("scales by height for a tall image", async () => {
        stubDom(100, 400, []);
        const shrunk = await shrinkDataUrlToFit(DATA_URL, 64);
        expect(shrunk?.to).toEqual({ width: 16, height: 64 });
    });

    it("never rounds a side down to zero", async () => {
        stubDom(1000, 3, []);
        const shrunk = await shrinkDataUrlToFit(DATA_URL, 16);
        expect(shrunk?.to).toEqual({ width: 16, height: 1 });
    });

    it("keeps an image exactly at the limit untouched", async () => {
        stubDom(64, 40, []);
        await expect(shrinkDataUrlToFit(DATA_URL, 64)).resolves.toBeUndefined();
    });
});
