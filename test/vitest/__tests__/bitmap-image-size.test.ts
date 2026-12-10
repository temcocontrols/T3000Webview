import { beforeEach, describe, expect, it } from "vitest";

import {
    BITMAP_SIZE_OPTIONS,
    DEFAULT_BITMAP_SIZE_PX,
    MAX_BITMAP_FILE_BYTES,
    MAX_BITMAP_PUSH_BYTES,
    PANEL_IMAGE_CACHE_KB,
    decodedImageKb,
    exceedsPushBudget,
    fitDataUrlToBox,
    formatBytes,
    shrinkDataUrlToFit
} from "../../../src/lib/eez-studio/project-editor/ui-components/image-size";

/**
 * The bitmap size buttons are only safe if the resize itself is predictable: the device has no way to
 * scale an image widget (the firmware always draws a bitmap at its natural size), so whatever the
 * dialog stores is exactly what the panel shows. This pins the aspect-ratio rule, the decoded-RAM
 * arithmetic behind the "≈ N KB" line, the screen-box fit, and the two device ceilings: the 512 KB
 * upload body (`read_body_dynamic`) and the panel's image cache.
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
    it("counts decoded ARGB8888 bytes, the way the panel holds a bitmap in RAM", () => {
        expect(decodedImageKb(16, 16)).toBe(1);
        expect(decodedImageKb(64, 64)).toBe(16);
        expect(decodedImageKb(512, 512)).toBe(1024);
        // 480×320 is the panel screen: 600 KB, i.e. it only fits a cache of that size.
        expect(decodedImageKb(480, 320)).toBe(600);
        expect(decodedImageKb(480, 320)).toBeLessThan(PANEL_IMAGE_CACHE_KB);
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
        expect(formatBytes(MAX_BITMAP_FILE_BYTES)).toBe("384 KB");
        expect(formatBytes(2.5 * 1024 * 1024)).toBe("2.5 MB");
    });
});

describe("the device limits", () => {
    it("caps one upload body at 512 KB, the way the firmware reads it", () => {
        expect(MAX_BITMAP_PUSH_BYTES).toBe(512 * 1024);
    });

    it("derives the file ceiling from base64 expansion", () => {
        // base64 turns n bytes into 4·⌈n/3⌉, so ~384 KB of file fits a 512 KB body.
        expect(MAX_BITMAP_FILE_BYTES).toBeLessThan(MAX_BITMAP_PUSH_BYTES);
        expect(Math.ceil((MAX_BITMAP_FILE_BYTES * 4) / 3)).toBeLessThanOrEqual(
            MAX_BITMAP_PUSH_BYTES
        );
        expect(formatBytes(MAX_BITMAP_FILE_BYTES)).toBe("384 KB");
    });

    it("rejects a data URL whose base64 would not fit the body", () => {
        expect(exceedsPushBudget(DATA_URL)).toBe(false);
        const huge = "data:image/png;base64," + "A".repeat(MAX_BITMAP_PUSH_BYTES);
        expect(exceedsPushBudget(huge)).toBe(true);
    });
});

describe("fitDataUrlToBox", () => {
    it("fits a landscape photo inside the screen box", async () => {
        stubDom(1000, 667, []);
        const fitted = await fitDataUrlToBox(DATA_URL, 480, 320);
        expect(fitted?.to).toEqual({ width: 480, height: 320 });
    });

    it("fits by height for a portrait image", async () => {
        stubDom(300, 900, []);
        const fitted = await fitDataUrlToBox(DATA_URL, 480, 320);
        expect(fitted?.to).toEqual({ width: 107, height: 320 });
    });

    it("leaves an image that already fits inside the box alone", async () => {
        stubDom(320, 240, []);
        await expect(
            fitDataUrlToBox(DATA_URL, 480, 320)
        ).resolves.toBeUndefined();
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
